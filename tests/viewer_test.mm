// Sends real event objects to the viewer and checks what the camera does:
// viewer-test <samples>
#import <Cocoa/Cocoa.h>
#import <Quartz/Quartz.h>

#import "GQLViewerView.h"

@interface PreviewViewController : NSViewController <QLPreviewingController>
@end

static int failures = 0;
#define CHECK(condition)                                                                       \
    do {                                                                                       \
        if (!(condition)) ++failures, printf("line %d: failed: %s\n", __LINE__, #condition); \
    } while (0)

// AppKit has no public way to make these events.
@interface GestureEvent : NSEvent
@property(nonatomic) NSPoint point;
@property(nonatomic) CGFloat amount;
@end
@implementation GestureEvent
- (NSPoint)locationInWindow { return self.point; }
- (CGFloat)magnification { return self.amount; }
- (float)rotation { return (float)self.amount; }
@end

static NSWindow *window;
static GQLViewerView *viewer;

static void mouse(NSEventType type, CGFloat x, CGFloat y, NSEventModifierFlags flags, NSInteger clicks) {
    NSEvent *e = [NSEvent mouseEventWithType:type location:NSMakePoint(x, y) modifierFlags:flags timestamp:0
                                windowNumber:window.windowNumber context:nil eventNumber:0 clickCount:clicks pressure:1];
    NSView *v = [viewer hitTest:NSMakePoint(x, y)];
    CHECK(v == viewer.eventView);
    switch (type) {
        case NSEventTypeLeftMouseDown: [v mouseDown:e]; break;
        case NSEventTypeLeftMouseDragged: [v mouseDragged:e]; break;
        case NSEventTypeLeftMouseUp: [v mouseUp:e]; break;
        case NSEventTypeRightMouseDown: [v rightMouseDown:e]; break;
        case NSEventTypeRightMouseDragged: [v rightMouseDragged:e]; break;
        default: abort();
    }
}
static void drag(CGFloat dx, CGFloat dy, NSEventModifierFlags flags) {
    mouse(NSEventTypeLeftMouseDown, 300, 200, flags, 1);
    for (int i = 1; i <= 5; ++i) mouse(NSEventTypeLeftMouseDragged, 300 + dx * i / 5, 200 + dy * i / 5, flags, 1);
    mouse(NSEventTypeLeftMouseUp, 300 + dx, 200 + dy, flags, 1);
}
static void scroll(int dx, int dy, bool trackpad, CGEventFlags flags) {
    CGEventRef e = CGEventCreateScrollWheelEvent(nullptr, trackpad ? kCGScrollEventUnitPixel : kCGScrollEventUnitLine, 2, dy, dx);
    if (trackpad) {
        CGEventSetIntegerValueField(e, kCGScrollWheelEventIsContinuous, 1);
        CGEventSetIntegerValueField(e, kCGScrollWheelEventScrollPhase, 2);  // changed
    }
    CGEventSetFlags(e, flags);
    [viewer.eventView scrollWheel:[NSEvent eventWithCGEvent:e]];
    CFRelease(e);
}
static double value(NSString *key) { return viewer.cameraState[key].doubleValue; }
static bool turned(NSDictionary *a) {
    double dot = 0;
    for (NSString *k in @[ @"qx", @"qy", @"qz", @"qw" ]) dot += [a[k] doubleValue] * value(k);
    return fabs(dot) < 0.9999;
}
static bool moved(NSDictionary *a) {
    double d = 0;
    for (NSString *k in @[ @"x", @"y", @"z" ]) d += fabs([a[k] doubleValue] - value(k));
    return d > 0.1;
}
static bool zoomed(NSDictionary *a) { return fabs([a[@"halfHeight"] doubleValue] / value(@"halfHeight") - 1) > 0.001; }

static NSError *load(NSString *path) {
    __block NSError *result = nil;
    __block BOOL done = NO;
    [viewer loadURL:[NSURL fileURLWithPath:path] completion:^(NSError *error) { result = error; done = YES; }];
    NSDate *limit = [NSDate dateWithTimeIntervalSinceNow:60];
    while (!done && limit.timeIntervalSinceNow > 0) [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
    CHECK(done);
    return result;
}

static NSBitmapImageRep *picture(NSString *saveTo) {
    NSBitmapImageRep *rep = [NSBitmapImageRep imageRepWithData:[viewer snapshot].TIFFRepresentation];
    if (saveTo) [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:saveTo atomically:YES];
    return rep;
}
// The view with its controls, which a picture of the scene doesn't have.
static void wholeView(NSString *saveTo, NSString *appearance) {
    window.appearance = [NSAppearance appearanceNamed:appearance];
    [viewer layoutSubtreeIfNeeded];
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.1]];
    NSBitmapImageRep *rep = [viewer bitmapImageRepForCachingDisplayInRect:viewer.bounds];
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:rep];
    [[viewer snapshot] drawInRect:viewer.bounds];
    for (NSView *v in viewer.subviews) {
        if (v.hidden || v.isHiddenOrHasHiddenAncestor || v == viewer.eventView || [v isKindOfClass:NSClassFromString(@"SCNView")]) continue;
        NSBitmapImageRep *part = [v bitmapImageRepForCachingDisplayInRect:v.bounds];
        [v cacheDisplayInRect:v.bounds toBitmapImageRep:part];
        [part drawInRect:v.frame fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1 respectFlipped:YES hints:nil];
    }
    [NSGraphicsContext restoreGraphicsState];
    [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:saveTo atomically:YES];
}
// How much of the picture differs from the background.
static double coverage(NSBitmapImageRep *r) {
    NSColor *background = [r colorAtX:1 y:1];
    int hits = 0, total = 0;
    for (NSInteger y = 0; y < r.pixelsHigh; y += 7)
        for (NSInteger x = 0; x < r.pixelsWide; x += 7, ++total) {
            NSColor *c = [r colorAtX:x y:y];
            hits += fabs(c.redComponent - background.redComponent) + fabs(c.blueComponent - background.blueComponent) > 0.05;
        }
    return total ? (double)hits / total : 0;
}

static void run(double seconds) { [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:seconds]]; }
// Waits for a model or a message, which also end the spinner.
static bool finished(GQLViewerView *view, NSTextField *message) {
    NSDate *limit = [NSDate dateWithTimeIntervalSinceNow:15];
    while (view.stepCount == 0 && message.stringValue.length == 0 && limit.timeIntervalSinceNow > 0) run(0.02);
    return view.stepCount > 0 || message.stringValue.length > 0;
}
// Quick Look can hide a preview while it loads, and show it again.
static void hideWhileLoading(NSString *samples) {
    NSMutableString *text = [NSMutableString stringWithString:@"G21 G90\n"];
    for (int i = 0; i < 1000000; ++i) [text appendFormat:@"G1 X%d Y%d Z%d F900\n", i % 97, i % 89, -(i / 10000)];
    NSString *large = [samples stringByAppendingPathComponent:@"large.nc"];
    CHECK([text writeToFile:large atomically:YES encoding:NSUTF8StringEncoding error:nil]);

    PreviewViewController *controller = [[PreviewViewController alloc] init];
    GQLViewerView *view = (GQLViewerView *)controller.view;
    NSTextField *message = [view valueForKey:@"_message"];
    void (^open)(NSString *) = ^(NSString *path) {
        [controller preparePreviewOfFileAtURL:[NSURL fileURLWithPath:path] completionHandler:^(NSError *error) { CHECK(error == nil); }];
    };
    [controller viewWillAppear];  // nothing to load yet
    CHECK(view.stepCount == 0 && message.stringValue.length == 0);

    open(large);
    CHECK(finished(view, message) && view.stepCount > 0);
    NSInteger largeSteps = view.stepCount;
    // Hidden after it was loaded: it stays as it is.
    view.step = 5;
    [controller viewDidDisappear];
    [controller viewWillAppear];
    run(0.1);
    CHECK(view.step == 5 && view.stepCount == largeSteps);

    for (int times = 1; times <= 2; ++times) {
        open(large);
        for (int i = 0; i < times; ++i) {
            run(0.05);
            CHECK(view.stepCount == 0);  // still loading
            [controller viewDidDisappear];
            run(0.05);
            [controller viewWillAppear];
        }
        CHECK(finished(view, message) && view.stepCount == largeSteps);
    }

    // The same for a file that can't be shown.
    open(@"/nonexistent/a.gcode");
    [controller viewDidDisappear];
    [controller viewWillAppear];
    CHECK(finished(view, message) && view.stepCount == 0);

    // An old file never replaces a new one.
    NSString *small = [samples stringByAppendingPathComponent:@"bracket.nc"];
    open(large);
    run(0.05);
    [controller viewDidDisappear];
    open(small);
    [controller viewWillAppear];
    CHECK(finished(view, message) && view.stepCount > 0 && view.stepCount != largeSteps);
    NSInteger smallSteps = view.stepCount;
    run(3);
    [controller viewDidDisappear];
    [controller viewWillAppear];
    run(1);
    CHECK(view.stepCount == smallSteps);
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc != 2) return 64;
        NSString *samples = @(argv[1]);
        [NSApplication sharedApplication];
        NSApp.activationPolicy = NSApplicationActivationPolicyProhibited;
        window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 600, 400) styleMask:NSWindowStyleMaskTitled
                                               backing:NSBackingStoreBuffered defer:NO];
        viewer = [[GQLViewerView alloc] initWithFrame:NSMakeRect(0, 0, 600, 400)];
        window.contentView = viewer;

        for (NSString *name in @[ @"vase-prusa.gcode", @"vase-cura.gcode", @"vase-plain.gco", @"bracket.nc" ]) {
            CHECK(load([samples stringByAppendingPathComponent:name]) == nil);
            double c = coverage(picture([samples stringByAppendingFormat:@"/view-%@.png", name]));
            printf("%s covers %.0f%% of the view\n", name.UTF8String, c * 100);
            CHECK(c > 0.05 && c < 0.9);
        }
        CHECK(load([samples stringByAppendingPathComponent:@"vase-prusa.gcode"]) == nil);
        NSDictionary *fitted = viewer.cameraState, *s;
        // Nothing moves until the user does something.
        NSBitmapImageRep *before = picture([samples stringByAppendingString:@"/view-still.png"]);
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:3]];
        CHECK([viewer.cameraState isEqual:fitted]);
        NSBitmapImageRep *after = picture([samples stringByAppendingString:@"/view-still.png"]);
        CHECK([before.TIFFRepresentation isEqual:after.TIFFRepresentation]);

        drag(80, 30, 0);
        CHECK(turned(fitted) && !zoomed(fitted));
        picture([samples stringByAppendingString:@"/view-rotated.png"]);

        s = viewer.cameraState, drag(60, 20, NSEventModifierFlagShift);
        CHECK(!turned(s) && moved(s) && !zoomed(s));
        s = viewer.cameraState, drag(0, 40, NSEventModifierFlagOption);
        CHECK(!turned(s) && value(@"halfHeight") < [s[@"halfHeight"] doubleValue]);
        s = viewer.cameraState;
        mouse(NSEventTypeRightMouseDown, 200, 200, 0, 1), mouse(NSEventTypeRightMouseDragged, 240, 230, 0, 1);
        CHECK(!turned(s) && moved(s) && !zoomed(s));

        // Double-click shows everything again.
        mouse(NSEventTypeLeftMouseDown, 300, 200, 0, 2), mouse(NSEventTypeLeftMouseUp, 300, 200, 0, 2);
        CHECK(value(@"magnification") > 0.9 && value(@"magnification") < 3);

        s = viewer.cameraState, scroll(0, 3, false, 0);  // a wheel, rolled away
        CHECK(!turned(s) && value(@"halfHeight") < [s[@"halfHeight"] doubleValue]);
        s = viewer.cameraState, scroll(0, -3, false, 0);
        CHECK(value(@"halfHeight") > [s[@"halfHeight"] doubleValue]);
        s = viewer.cameraState, scroll(25, 10, true, 0);  // two fingers
        CHECK(!turned(s) && moved(s) && !zoomed(s));
        s = viewer.cameraState, scroll(0, 10, true, kCGEventFlagMaskAlternate);
        CHECK(!turned(s) && zoomed(s));

        GestureEvent *g = [[GestureEvent alloc] init];
        g.point = NSMakePoint(350, 220);
        g.amount = 0.3;
        s = viewer.cameraState, [viewer.eventView magnifyWithEvent:g];
        CHECK(!turned(s) && fabs([s[@"halfHeight"] doubleValue] / value(@"halfHeight") - 1.3) < 1e-6);
        g.amount = 15;
        s = viewer.cameraState, [viewer.eventView rotateWithEvent:g];
        CHECK(turned(s) && !zoomed(s));
        [viewer.eventView smartMagnifyWithEvent:g];
        CHECK(value(@"magnification") > 0.9 && value(@"magnification") < 3);

        // The tool changes what a plain drag does.
        viewer.tool = GQLToolMove;
        s = viewer.cameraState, drag(40, 0, 0);
        CHECK(!turned(s) && moved(s));
        viewer.tool = GQLToolZoom;
        s = viewer.cameraState, drag(0, 40, 0);
        CHECK(!turned(s) && zoomed(s));

        // The slider: less and less is drawn, and nothing else changes.
        for (NSString *name in @[ @"vase-prusa.gcode", @"bracket.nc" ]) {
            CHECK(load([samples stringByAppendingPathComponent:name]) == nil);
            CHECK(viewer.step == viewer.stepCount && viewer.stepCount > 50);
            s = viewer.cameraState;
            double all = coverage(picture(nil));
            viewer.step = viewer.stepCount / 3;
            double part = coverage(picture([samples stringByAppendingFormat:@"/view-part-%@.png", name]));
            viewer.step = 1;
            double least = coverage(picture([samples stringByAppendingFormat:@"/view-first-%@.png", name]));
            printf("%s: %.1f%%, a third %.1f%%, one step %.1f%%\n", name.UTF8String, all * 100, part * 100, least * 100);
            CHECK(all > part && part > least);
            CHECK(!turned(s) && !moved(s) && !zoomed(s));
            viewer.step = 1000000;
            CHECK(viewer.step == viewer.stepCount && fabs(coverage(picture(nil)) - all) < 0.001);
            // Travel moves can be switched on and off.
            BOOL shown = viewer.showsTravel;
            CHECK(shown == [name hasSuffix:@"nc"]);
            viewer.showsTravel = !shown;
            double changed = coverage(picture([samples stringByAppendingFormat:@"/view-travel-%@.png", name]));
            CHECK(shown ? changed < all : changed >= all);
        }

        // Lines without a real width don't become thick when they are enlarged.
        CHECK(load([samples stringByAppendingPathComponent:@"bracket.nc"]) == nil);
        g.point = NSMakePoint(300, 200);
        g.amount = 9;
        [viewer.eventView magnifyWithEvent:g];
        picture([samples stringByAppendingString:@"/view-enlarged.png"]);

        [viewer setFrameSize:NSMakeSize(900, 640)];
        viewer.tool = GQLToolRotate;
        for (NSString *name in @[ @"vase-bambu.gcode", @"bracket.nc", @"macro.ngc" ])
            for (NSString *appearance in @[ NSAppearanceNameAqua, NSAppearanceNameDarkAqua ]) {
                CHECK(load([samples stringByAppendingPathComponent:name]) == nil);
                viewer.step = viewer.stepCount * 3 / 4;
                wholeView([samples stringByAppendingFormat:@"/whole-%@-%@.png", name, appearance], appearance);
            }
        [viewer setFrameSize:NSMakeSize(600, 400)];
        for (NSString *name in @[ @"weather.nc", @"letter.ngc", @"no-moves.gcode" ]) {
            NSError *error = load([samples stringByAppendingPathComponent:name]);
            CHECK(error != nil);
            printf("%s: %s\n", name.UTF8String, error.localizedDescription.UTF8String);
        }

        // Quick Look keeps the keyboard, and dragging doesn't move the window.
        CHECK(!viewer.eventView.acceptsFirstResponder && !viewer.eventView.mouseDownCanMoveWindow);
        CHECK([viewer.eventView acceptsFirstMouse:nil]);

        [viewer setFrameSize:NSMakeSize(200, 120)];  // a Finder column
        [viewer setFrameSize:NSMakeSize(600, 400)];
        CHECK(load(@"/nonexistent/a.gcode") != nil);
        [viewer setFrameSize:NSMakeSize(610, 410)];
        for (NSView *v in viewer.subviews)
            if ([v isKindOfClass:NSVisualEffectView.class]) CHECK(v.hidden);  // no tools on top of the message
        hideWhileLoading(samples);
    }
    printf(failures ? "%d checks failed\n" : "all checks passed\n", failures);
    return failures != 0;
}
