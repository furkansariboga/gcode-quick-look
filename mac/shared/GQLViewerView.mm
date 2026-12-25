#import "GQLViewerView.h"

#import <SceneKit/SceneKit.h>
#import <os/log.h>

#import "GQLScene.h"

#include <atomic>
#include <cmath>
#include <memory>

@class GQLEventView;

@interface GQLViewerView ()
- (void)rotateBy:(NSPoint)delta;
- (void)beginRotationAt:(NSPoint)point;
- (void)moveBy:(NSPoint)delta;
- (void)zoomBy:(double)factor at:(NSPoint)point;
- (void)rollBy:(double)radians;
- (void)fit;
@end

// Receives all mouse and trackpad events. Points are from the center, y up.
@interface GQLEventView : NSView
@property(nonatomic, weak) GQLViewerView *viewer;
@end

@implementation GQLEventView {
    NSPoint _last, _start;
    BOOL _moved;
    GQLTool _dragTool;
}

// Quick Look moves its window when the background is dragged, and its panel
// isn't always the key window. Both must not get in the way.
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
// Space, Escape and the arrow keys belong to Quick Look.
- (BOOL)acceptsFirstResponder { return NO; }

- (NSPoint)pointOf:(NSEvent *)event {
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    return NSMakePoint(p.x - NSMidX(self.bounds), p.y - NSMidY(self.bounds));
}

- (void)beginDrag:(NSEvent *)event tool:(GQLTool)tool {
    _last = _start = [self pointOf:event];
    _moved = NO;
    _dragTool = tool;
    if (tool == GQLToolRotate) [self.viewer beginRotationAt:_start];
}
- (void)continueDrag:(NSEvent *)event {
    NSPoint p = [self pointOf:event];
    NSPoint delta = NSMakePoint(p.x - _last.x, p.y - _last.y);
    if (delta.x == 0 && delta.y == 0) return;
    _last = p;
    _moved = YES;
    switch (_dragTool) {
        case GQLToolRotate: [self.viewer rotateBy:delta]; break;
        case GQLToolMove: [self.viewer moveBy:delta]; break;
        case GQLToolZoom: [self.viewer zoomBy:exp(delta.y * 0.01) at:_start]; break;
    }
}

- (void)mouseDown:(NSEvent *)event {
    NSEventModifierFlags flags = event.modifierFlags;
    GQLTool tool = self.viewer.tool;
    if (flags & (NSEventModifierFlagShift | NSEventModifierFlagControl)) tool = GQLToolMove;
    else if (flags & NSEventModifierFlagOption) tool = GQLToolZoom;
    [self beginDrag:event tool:tool];
}
- (void)mouseDragged:(NSEvent *)event { [self continueDrag:event]; }
- (void)mouseUp:(NSEvent *)event {
    if (event.clickCount == 2 && !_moved) [self.viewer fit];
}
- (void)rightMouseDown:(NSEvent *)event { [self beginDrag:event tool:GQLToolMove]; }
- (void)rightMouseDragged:(NSEvent *)event { [self continueDrag:event]; }
- (void)rightMouseUp:(NSEvent *)event {}
- (void)otherMouseDown:(NSEvent *)event { [self beginDrag:event tool:GQLToolMove]; }
- (void)otherMouseDragged:(NSEvent *)event { [self continueDrag:event]; }
- (void)otherMouseUp:(NSEvent *)event {}

- (void)scrollWheel:(NSEvent *)event {
    // A trackpad (and a Magic Mouse) reports phases, a wheel doesn't.
    BOOL touch = event.phase != NSEventPhaseNone || event.momentumPhase != NSEventPhaseNone;
    double dx = event.scrollingDeltaX, dy = event.scrollingDeltaY;
    if (touch && !(event.modifierFlags & (NSEventModifierFlagOption | NSEventModifierFlagCommand))) {
        [self.viewer moveBy:NSMakePoint(dx, -dy)];
        return;
    }
    double amount = fabs(dy) >= fabs(dx) ? dy : dx;  // Shift swaps the axes
    // Rolling the wheel away enlarges, whatever the scroll direction setting is.
    if (event.isDirectionInvertedFromDevice) amount = -amount;
    double step = event.hasPreciseScrollingDeltas ? 0.01 : 0.12;
    [self.viewer zoomBy:exp(MAX(-0.7, MIN(0.7, amount * step))) at:[self pointOf:event]];
}
- (void)magnifyWithEvent:(NSEvent *)event { [self.viewer zoomBy:MAX(0.2, 1 + event.magnification) at:[self pointOf:event]]; }
- (void)rotateWithEvent:(NSEvent *)event { [self.viewer rollBy:event.rotation * M_PI / 180]; }
- (void)smartMagnifyWithEvent:(NSEvent *)event { [self.viewer fit]; }

- (BOOL)isAccessibilityElement { return YES; }
- (NSAccessibilityRole)accessibilityRole { return NSAccessibilityImageRole; }
- (NSString *)accessibilityLabel { return @"Tool path"; }

@end

// Controls that react to the first click, although Quick Look isn't active.
@interface GQLButton : NSButton
@end
@implementation GQLButton
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)acceptsFirstResponder { return NO; }
@end
@interface GQLSegments : NSSegmentedControl
@end
@implementation GQLSegments
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)acceptsFirstResponder { return NO; }
@end
@interface GQLPopUp : NSPopUpButton
@end
@implementation GQLPopUp
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)acceptsFirstResponder { return NO; }
@end

@interface GQLSlider : NSSlider
@end
@implementation GQLSlider
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)acceptsFirstResponder { return NO; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
@end

static NSVisualEffectView *panel(void) {
    NSVisualEffectView *v = [[NSVisualEffectView alloc] initWithFrame:NSZeroRect];
    v.material = NSVisualEffectMaterialPopover;
    v.blendingMode = NSVisualEffectBlendingModeWithinWindow;
    v.state = NSVisualEffectStateActive;
    v.wantsLayer = YES;
    v.layer.cornerRadius = 8;
    v.layer.masksToBounds = YES;
    v.hidden = YES;
    return v;
}

@implementation GQLViewerView {
    SCNView *_sceneView;
    GQLEventView *_eventView;
    NSVisualEffectView *_bar, *_steps;
    GQLSlider *_slider;
    GQLButton *_travel;
    GQLSegments *_tools;
    NSTextField *_info, *_note, *_legend, *_stepLabel, *_message;
    NSProgressIndicator *_spinner;
    SCNNode *_cameraNode;
    GQLPathScene *_path;
    GQLLoadedModel *_model;
    GQLCamera *_camera;
    std::shared_ptr<std::atomic<bool>> _stop;
    NSURL *_unfinished;  // until its load finishes
    void (^_completion)(NSError *);
}

- (instancetype)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) [self setUp];
    return self;
}
- (instancetype)initWithCoder:(NSCoder *)coder {
    if ((self = [super initWithCoder:coder])) [self setUp];
    return self;
}

- (void)setUp {
    _camera = gql_camera_new();
    NSAutoresizingMaskOptions fill = NSViewWidthSizable | NSViewHeightSizable;

    _sceneView = [[SCNView alloc] initWithFrame:self.bounds options:nil];
    _sceneView.autoresizingMask = fill;
    _sceneView.antialiasingMode = SCNAntialiasingModeMultisampling4X;
    _sceneView.allowsCameraControl = NO;
    _sceneView.hidden = YES;
    [self addSubview:_sceneView];

    _eventView = [[GQLEventView alloc] initWithFrame:self.bounds];
    _eventView.autoresizingMask = fill;
    _eventView.viewer = self;

    _message = [NSTextField wrappingLabelWithString:@""];
    _message.alignment = NSTextAlignmentCenter;
    _message.textColor = NSColor.secondaryLabelColor;
    _message.selectable = NO;
    _spinner = [[NSProgressIndicator alloc] initWithFrame:NSZeroRect];
    _spinner.style = NSProgressIndicatorStyleSpinning;
    _spinner.displayedWhenStopped = NO;
    _info = [NSTextField labelWithString:@""];
    _info.font = [NSFont monospacedDigitSystemFontOfSize:11 weight:NSFontWeightRegular];
    _info.textColor = NSColor.secondaryLabelColor;
    _info.lineBreakMode = NSLineBreakByTruncatingTail;
    [_info setContentCompressionResistancePriority:NSLayoutPriorityDefaultLow forOrientation:NSLayoutConstraintOrientationHorizontal];
    _note = [NSTextField wrappingLabelWithString:@""];
    _note.font = _info.font;
    _note.textColor = NSColor.systemOrangeColor;
    _note.selectable = NO;
    [_note setContentCompressionResistancePriority:NSLayoutPriorityDefaultLow forOrientation:NSLayoutConstraintOrientationHorizontal];
    _legend = [NSTextField labelWithString:@""];
    _legend.maximumNumberOfLines = 0;
    [self setUpBar];
    [self setUpSteps];

    for (NSView *v in @[ _message, _spinner, _info, _note, _legend, _bar, _steps ]) {
        v.translatesAutoresizingMaskIntoConstraints = NO;
        [self addSubview:v];
    }
    // Only the controls may take clicks away from the model.
    [self addSubview:_eventView positioned:NSWindowBelow relativeTo:_bar];
    [NSLayoutConstraint activateConstraints:@[
        [_message.centerXAnchor constraintEqualToAnchor:self.centerXAnchor],
        [_message.centerYAnchor constraintEqualToAnchor:self.centerYAnchor],
        [_message.widthAnchor constraintLessThanOrEqualToAnchor:self.widthAnchor constant:-40],
        [_spinner.centerXAnchor constraintEqualToAnchor:self.centerXAnchor],
        [_spinner.centerYAnchor constraintEqualToAnchor:self.centerYAnchor],
        [_info.leadingAnchor constraintEqualToAnchor:self.leadingAnchor constant:12],
        [_info.trailingAnchor constraintLessThanOrEqualToAnchor:self.trailingAnchor constant:-12],
        [_info.topAnchor constraintEqualToAnchor:self.topAnchor constant:10],
        [_bar.centerXAnchor constraintEqualToAnchor:self.centerXAnchor],
        [_bar.bottomAnchor constraintEqualToAnchor:self.bottomAnchor constant:-12],
        [_note.leadingAnchor constraintEqualToAnchor:_info.leadingAnchor],
        [_note.trailingAnchor constraintLessThanOrEqualToAnchor:_steps.leadingAnchor constant:-12],
        [_note.topAnchor constraintEqualToAnchor:_info.bottomAnchor constant:4],
        [_legend.leadingAnchor constraintEqualToAnchor:_info.leadingAnchor],
        [_legend.topAnchor constraintEqualToAnchor:_note.bottomAnchor constant:6],
        [_steps.trailingAnchor constraintEqualToAnchor:self.trailingAnchor constant:-12],
        [_steps.centerYAnchor constraintEqualToAnchor:self.centerYAnchor constant:-8],
        [_steps.heightAnchor constraintEqualToAnchor:self.heightAnchor multiplier:0.62],
    ]];
    [self updateLayoutForSize];
}

- (void)setUpBar {
    _tools = [GQLSegments segmentedControlWithLabels:@[ @"Rotate", @"Move", @"Zoom" ]
                                        trackingMode:NSSegmentSwitchTrackingSelectOne
                                              target:self
                                              action:@selector(chooseTool:)];
    _tools.selectedSegment = GQLToolRotate;
    _tools.toolTip = @"What dragging does. Shift-drag always moves.";
    [_tools setAccessibilityLabel:@"Drag tool"];
    GQLButton * (^button)(NSString *, NSString *, SEL) = ^(NSString *title, NSString *help, SEL action) {
        GQLButton *b = [GQLButton buttonWithTitle:title target:self action:action];
        b.toolTip = help;
        [b setAccessibilityLabel:help];
        return b;
    };
    GQLPopUp *views = [[GQLPopUp alloc] initWithFrame:NSZeroRect pullsDown:YES];
    [views addItemsWithTitles:@[ @"View", @"Isometric", @"Front", @"Back", @"Left", @"Right", @"Top", @"Bottom" ]];
    views.target = self;
    views.action = @selector(chooseView:);
    views.toolTip = @"Standard views";

    _travel = [GQLButton buttonWithTitle:@"Travel" target:self action:@selector(toggleTravel:)];
    [_travel setButtonType:NSButtonTypePushOnPushOff];
    _travel.toolTip = @"Show the moves between the work";

    NSStackView *stack = [NSStackView stackViewWithViews:@[
        _tools, button(@"−", @"Zoom out", @selector(zoomOut:)), button(@"+", @"Zoom in", @selector(zoomIn:)),
        button(@"Fit", @"Show everything", @selector(fitAction:)), views, _travel
    ]];
    stack.spacing = 6;
    stack.edgeInsets = NSEdgeInsetsMake(6, 8, 6, 8);
    stack.translatesAutoresizingMaskIntoConstraints = NO;
    for (NSControl *c in stack.arrangedSubviews) c.controlSize = NSControlSizeSmall;

    _bar = panel();
    [_bar addSubview:stack];
    [NSLayoutConstraint activateConstraints:@[
        [stack.leadingAnchor constraintEqualToAnchor:_bar.leadingAnchor], [stack.trailingAnchor constraintEqualToAnchor:_bar.trailingAnchor],
        [stack.topAnchor constraintEqualToAnchor:_bar.topAnchor], [stack.bottomAnchor constraintEqualToAnchor:_bar.bottomAnchor]
    ]];
}

- (void)setUpSteps {
    _slider = [[GQLSlider alloc] initWithFrame:NSMakeRect(0, 0, 20, 200)];
    _slider.vertical = YES;
    _slider.controlSize = NSControlSizeSmall;
    _slider.continuous = YES;
    _slider.target = self;
    _slider.action = @selector(slide:);
    _stepLabel = [NSTextField labelWithString:@""];
    _stepLabel.font = [NSFont monospacedDigitSystemFontOfSize:10 weight:NSFontWeightRegular];
    _stepLabel.alignment = NSTextAlignmentCenter;
    _stepLabel.maximumNumberOfLines = 2;
    _steps = panel();
    for (NSView *v in @[ _slider, _stepLabel ]) {
        v.translatesAutoresizingMaskIntoConstraints = NO;
        [_steps addSubview:v];
    }
    [NSLayoutConstraint activateConstraints:@[
        [_steps.widthAnchor constraintEqualToConstant:72], [_stepLabel.centerXAnchor constraintEqualToAnchor:_steps.centerXAnchor],
        [_stepLabel.widthAnchor constraintEqualToAnchor:_steps.widthAnchor constant:-4],
        [_stepLabel.topAnchor constraintEqualToAnchor:_steps.topAnchor constant:8], [_slider.centerXAnchor constraintEqualToAnchor:_steps.centerXAnchor],
        [_slider.topAnchor constraintEqualToAnchor:_stepLabel.bottomAnchor constant:6],
        [_slider.bottomAnchor constraintEqualToAnchor:_steps.bottomAnchor constant:-8]
    ]];
}

- (void)dealloc {
    if (_stop) *_stop = true;
    gql_camera_free(_camera);
}

#pragma mark Loading

- (void)cancel {
    if (_stop) *_stop = true;
    _stop = nullptr;
}

- (void)resume {
    if (_unfinished && !_stop) [self loadURL:_unfinished completion:_completion];
}

- (void)loadURL:(NSURL *)url completion:(void (^)(NSError *))completion {
    [self cancel];
    auto stop = std::make_shared<std::atomic<bool>>(false);
    _stop = stop;
    _unfinished = url;
    _completion = completion;
    _message.stringValue = @"";
    _info.stringValue = _note.stringValue = _legend.stringValue = @"";
    _model = nil;  // also keeps the controls away
    _sceneView.scene = nil;
    _path = nil;
    _sceneView.hidden = _bar.hidden = _steps.hidden = YES;
    [_spinner startAnimation:nil];
    __weak GQLViewerView *weakSelf = self;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSError *error = nil;
        GQLLoadedModel *model = [GQLLoadedModel modelWithContentsOfURL:url thumbnail:NO cancelled:^{ return (BOOL)stop->load(); } error:&error];
        GQLPathScene *path = model ? [[GQLPathScene alloc] initWithModel:model] : nil;
        dispatch_async(dispatch_get_main_queue(), ^{
            GQLViewerView *view = weakSelf;
            if (!view || *stop) return;
            view->_unfinished = nil;
            view->_completion = nil;
            [view->_spinner stopAnimation:nil];
            if (model) [view showModel:model path:path];
            else view->_message.stringValue = error.localizedDescription;
            if (completion) completion(error);
        });
    });
}

- (void)showModel:(GQLLoadedModel *)model path:(GQLPathScene *)path {
    SCNScene *scene = [SCNScene scene];
    [scene.rootNode addChildNode:path.node];
    _path = path;

    // The lights move with the camera, like a lamp on the viewer's shoulder.
    _cameraNode = [SCNNode node];
    _cameraNode.camera = [SCNCamera camera];
    _cameraNode.camera.usesOrthographicProjection = YES;
    void (^light)(SCNLightType, CGFloat, CGFloat, CGFloat) = ^(SCNLightType type, CGFloat intensity, CGFloat pitch, CGFloat yaw) {
        SCNNode *node = [SCNNode node];
        node.light = [SCNLight light];
        node.light.type = type;
        node.light.intensity = intensity;
        node.eulerAngles = SCNVector3Make(pitch, yaw, 0);
        [self->_cameraNode addChildNode:node];
    };
    light(SCNLightTypeAmbient, 260, 0, 0);
    light(SCNLightTypeDirectional, 720, -0.6, -0.45);
    light(SCNLightTypeDirectional, 260, 0.3, 0.8);
    [scene.rootNode addChildNode:_cameraNode];

    _model = model;
    _sceneView.scene = scene;
    _sceneView.pointOfView = _cameraNode;
    _sceneView.hidden = _bar.hidden = NO;
    NSString *facts = model.factsDescription;
    _info.stringValue = facts.length ? [NSString stringWithFormat:@"%@  ·  %@", model.sizeDescription, facts] : model.sizeDescription;
    _note.stringValue = @(model.view.note) ?: @"";
    _travel.title = model.view.print ? @"Travel" : @"Rapids";
    _travel.hidden = !path.hasTravel;
    _travel.state = path.showsTravel ? NSControlStateValueOn : NSControlStateValueOff;
    _slider.minValue = 1;
    _slider.maxValue = _slider.doubleValue = model.view.stepCount;
    _slider.toolTip = model.view.layers ? @"Show the print up to this layer" : @"Show the program up to this point";
    [_slider setAccessibilityLabel:model.view.layers ? @"Layer" : @"Progress"];
    [self updateSteps];
    gql_camera_set_model(_camera, model.handle);
    [self updateLegend];
    [self updateBackground];
    [self updateLayoutForSize];
#ifdef GQL_SELF_TEST
    [self performSelector:@selector(testEvents) withObject:nil afterDelay:1];
#elif defined(GQL_DIAGNOSTICS)
    for (NSNumber *delay in @[ @1, @3, @6 ]) [self performSelector:@selector(writeTimedDiagnostics) withObject:nil afterDelay:delay.doubleValue];
#endif
}

#pragma mark Camera

- (void)updateCamera {
    if (!_model) return;
    GQLCameraState s;
    gql_camera_state(_camera, &s);
    [SCNTransaction begin];
    SCNTransaction.disableActions = YES;
    _cameraNode.position = SCNVector3Make(s.eye[0], s.eye[1], s.eye[2]);
    _cameraNode.orientation = SCNVector4Make(s.quaternion[0], s.quaternion[1], s.quaternion[2], s.quaternion[3]);
    _cameraNode.camera.orthographicScale = s.halfHeight;
    _cameraNode.camera.zNear = s.nearPlane;
    _cameraNode.camera.zFar = s.farPlane;
    [_path setTubeRadius:1.3 * 2 * s.halfHeight / MAX(self.bounds.size.height, 1)];
    [SCNTransaction commit];
#ifdef GQL_DIAGNOSTICS
    [self recordDiagnostics];
#endif
}

- (void)beginRotationAt:(NSPoint)p {
    if (_model) gql_camera_begin_rotation(_camera, _model.handle, p.x, p.y);
}
- (void)rotateBy:(NSPoint)d {
    gql_camera_rotate(_camera, d.x, d.y);
    [self updateCamera];
}
- (void)moveBy:(NSPoint)d {
    gql_camera_pan(_camera, d.x, d.y);
    [self updateCamera];
}
- (void)zoomBy:(double)factor at:(NSPoint)p {
    gql_camera_zoom(_camera, factor, p.x, p.y);
    [self updateCamera];
}
- (void)rollBy:(double)radians {
    gql_camera_roll(_camera, radians);
    [self updateCamera];
}
- (void)fit {
    gql_camera_fit(_camera);
    [self updateCamera];
}

- (void)chooseTool:(id)sender { _tool = (GQLTool)_tools.selectedSegment; }
- (void)setTool:(GQLTool)tool {
    _tool = tool;
    _tools.selectedSegment = tool;
}
- (void)zoomIn:(id)sender { [self zoomBy:1.4 at:NSZeroPoint]; }
- (void)zoomOut:(id)sender { [self zoomBy:1 / 1.4 at:NSZeroPoint]; }
- (void)fitAction:(id)sender { [self fit]; }
- (void)chooseView:(NSPopUpButton *)sender {
    if (sender.indexOfSelectedItem < 1) return;
    gql_camera_set_standard_view(_camera, (GQLStandardView)(sender.indexOfSelectedItem - 1));
    [self updateCamera];
}

#pragma mark Steps

- (NSInteger)stepCount { return _model ? (NSInteger)_model.view.stepCount : 0; }
- (NSInteger)step { return _path.step; }
- (void)setStep:(NSInteger)step {
    _path.step = step;
    _slider.doubleValue = _path.step;
    [self updateSteps];
#ifdef GQL_DIAGNOSTICS
    [self recordDiagnostics];
#endif
}
- (void)slide:(id)sender {
    NSInteger step = lround(_slider.doubleValue);
    if (step != _path.step) self.step = step;
}
- (BOOL)showsTravel { return _path.showsTravel; }
- (void)setShowsTravel:(BOOL)shows {
    _path.showsTravel = shows;
    _travel.state = shows ? NSControlStateValueOn : NSControlStateValueOff;
    [self updateLegend];
}
- (void)toggleTravel:(NSButton *)sender { self.showsTravel = sender.state == NSControlStateValueOn; }

- (void)updateSteps {
    GQLModelView v = _model.view;
    NSInteger step = _path.step;
    if (step < 1) return;
    double z = v.steps[step - 1];
    BOOL inch = !strcmp(v.unit, "in");
    NSString *height = [NSString localizedStringWithFormat:inch ? @"Z %.3f" : @"Z %.2f", inch ? z / 25.4 : z];
    NSString *top = v.layers ? [NSString stringWithFormat:@"%ld / %zu", (long)llround((double)step * v.layerCount / v.stepCount), v.layerCount]
                             : [NSString stringWithFormat:@"%ld %%", (long)(step * 100 / (NSInteger)v.stepCount)];
    _stepLabel.stringValue = [NSString stringWithFormat:@"%@\n%@", top, height];
}

- (void)updateLegend {
    NSMutableAttributedString *text = [[NSMutableAttributedString alloc] init];
    GQLModelView v = _model.view;
    NSFont *font = [NSFont systemFontOfSize:10];
    for (size_t i = 0; _model && i < v.groupCount; ++i) {
        const GQLGroup &g = v.groups[i];
        if (!g.name[0] || (g.travel && !self.showsTravel)) continue;
        NSColor *color = [NSColor colorWithSRGBRed:g.rgb[0] / 255.0 green:g.rgb[1] / 255.0 blue:g.rgb[2] / 255.0 alpha:1];
        NSString *line = [NSString stringWithFormat:@" %@", @(g.name)];
        [text appendAttributedString:[[NSAttributedString alloc] initWithString:text.length ? @"\n■" : @"■"
                                                                     attributes:@{NSFontAttributeName : font, NSForegroundColorAttributeName : color}]];
        [text appendAttributedString:[[NSAttributedString alloc]
                                         initWithString:line
                                             attributes:@{NSFontAttributeName : font, NSForegroundColorAttributeName : NSColor.secondaryLabelColor}]];
    }
    _legend.attributedStringValue = text;
}

#pragma mark Appearance

- (void)updateLayoutForSize {
    NSSize size = self.bounds.size;
    _steps.hidden = !_model || self.stepCount < 2 || size.width < 300 || size.height < 260;
    gql_camera_set_viewport(_camera, size.width, size.height, _steps.hidden ? 0 : 84);
    // In a Finder column there is only room for the model.
    _tools.hidden = size.width < 420;
    _bar.hidden = !_model || size.width < 260 || size.height < 160;
    _info.hidden = size.height < 160;
    _note.hidden = size.height < 160 || _note.stringValue.length == 0;
    _legend.hidden = size.width < 420 || size.height < 340;
    _travel.hidden = !_path.hasTravel || size.width < 520;
    [self updateCamera];
}
- (void)setFrameSize:(NSSize)size {
    [super setFrameSize:size];
    if (_camera) [self updateLayoutForSize];
}
- (void)updateBackground {
    BOOL dark = [[self.effectiveAppearance bestMatchFromAppearancesWithNames:@[ NSAppearanceNameAqua, NSAppearanceNameDarkAqua ]]
        isEqual:NSAppearanceNameDarkAqua];
    CGFloat gray = dark ? 0.17 : 0.95;
    _sceneView.backgroundColor = [NSColor colorWithSRGBRed:gray green:gray blue:gray + 0.01 alpha:1];
}
- (void)viewDidChangeEffectiveAppearance {
    [super viewDidChangeEffectiveAppearance];
    [self updateBackground];
}
- (BOOL)mouseDownCanMoveWindow { return NO; }

#pragma mark Tests

- (NSView *)eventView { return _eventView; }
- (NSDictionary *)cameraState {
    GQLCameraState s;
    gql_camera_state(_camera, &s);
    return @{
        @"qx" : @(s.quaternion[0]), @"qy" : @(s.quaternion[1]), @"qz" : @(s.quaternion[2]), @"qw" : @(s.quaternion[3]),
        @"x" : @(s.eye[0]), @"y" : @(s.eye[1]), @"z" : @(s.eye[2]), @"halfHeight" : @(s.halfHeight), @"magnification" : @(s.magnification), @"step" : @(_path.step)
    };
}
- (NSImage *)snapshot { return [_sceneView snapshot]; }

#ifdef GQL_DIAGNOSTICS
// Only in test builds: writes what the extension shows to the system log, which
// tests/verify_quicklook.py reads.
- (void)recordDiagnostics {
    [NSObject cancelPreviousPerformRequestsWithTarget:self selector:@selector(writeDiagnostics) object:nil];
    [self performSelector:@selector(writeDiagnostics) withObject:nil afterDelay:0.15];
}
#ifdef GQL_SELF_TEST
// Quick Look forwards no synthetic events to an extension, so the test build
// sends them itself, through its real window and the normal search for the view.
- (void)testEvents {
    static os_log_t log = os_log_create("io.github.furkansariboga.GCodeQuickLook", "diagnostics");
    NSWindow *window = self.window;
    NSPoint center = [self convertPoint:NSMakePoint(NSMidX(self.bounds), NSMidY(self.bounds)) toView:nil];
    void (^mouse)(NSEventType, int, NSEventModifierFlags) = ^(NSEventType type, int i, NSEventModifierFlags flags) {
        [window sendEvent:[NSEvent mouseEventWithType:type location:NSMakePoint(center.x + i * 12, center.y + i * 5) modifierFlags:flags
                                            timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber
                                              context:nil eventNumber:i clickCount:1 pressure:1]];
    };
    void (^drag)(NSEventType, NSEventType, NSEventType, NSEventModifierFlags) = ^(NSEventType down, NSEventType move, NSEventType up, NSEventModifierFlags flags) {
        mouse(down, 0, flags);
        for (int i = 1; i <= 8; ++i) mouse(move, i, flags);
        mouse(up, 8, flags);
    };
    void (^scroll)(bool, int, int) = ^(bool trackpad, int dx, int dy) {
        for (int i = 0; i < 4; ++i) {
            CGEventRef e = CGEventCreateScrollWheelEvent(nullptr, trackpad ? kCGScrollEventUnitPixel : kCGScrollEventUnitLine, 2, dy, dx);
            if (trackpad) {
                CGEventSetIntegerValueField(e, kCGScrollWheelEventIsContinuous, 1);
                CGEventSetIntegerValueField(e, kCGScrollWheelEventScrollPhase, i == 0 ? 1 : i == 3 ? 4 : 2);
            }
            [[window.contentView hitTest:[window.contentView.superview convertPoint:center fromView:nil]] scrollWheel:[NSEvent eventWithCGEvent:e]];
            CFRelease(e);
        }
    };
    NSArray *steps = @[
        @[ @"rotated by a drag", ^{ drag(NSEventTypeLeftMouseDown, NSEventTypeLeftMouseDragged, NSEventTypeLeftMouseUp, 0); } ],
        @[ @"moved by a right-drag", ^{ drag(NSEventTypeRightMouseDown, NSEventTypeRightMouseDragged, NSEventTypeRightMouseUp, 0); } ],
        @[ @"moved by a shift-drag", ^{ drag(NSEventTypeLeftMouseDown, NSEventTypeLeftMouseDragged, NSEventTypeLeftMouseUp, NSEventModifierFlagShift); } ],
        @[ @"zoomed by a wheel", ^{ scroll(false, 0, 2); } ],
        @[ @"moved by two fingers", ^{ scroll(true, -15, 10); } ],
        // A real slider follows the mouse in a loop of its own, so this only sets it.
        @[ @"sliced by the slider", ^{
            self->_slider.doubleValue = self.stepCount / 2;
            [self->_slider sendAction:self->_slider.action to:self->_slider.target];
        } ]
    ];
    for (NSUInteger i = 0; i < steps.count; ++i)
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(i * 0.6 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
            os_log(log, "expect %{public}@", steps[i][0]);
            ((void (^)(void))steps[i][1])();
        });
}
#endif
- (void)writeTimedDiagnostics { [self writeDiagnostics]; }
- (void)writeDiagnostics {
    static int count = 0;
    ++count;
    static os_log_t log = os_log_create("io.github.furkansariboga.GCodeQuickLook", "diagnostics");
    NSData *state = [NSJSONSerialization dataWithJSONObject:self.cameraState options:0 error:nil];
    os_log(log, "state %d %{public}@", count, [[NSString alloc] initWithData:state encoding:NSUTF8StringEncoding]);
    NSImage *full = [self snapshot];
    NSBitmapImageRep *small = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:nullptr pixelsWide:600 pixelsHigh:450 bitsPerSample:8 samplesPerPixel:4
                                                                        hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:small];
    [full drawInRect:NSMakeRect(0, 0, 600, 450)];
    [NSGraphicsContext restoreGraphicsState];
    NSString *text = [[small representationUsingType:NSBitmapImageFileTypeJPEG properties:@{NSImageCompressionFactor : @0.6}] base64EncodedStringWithOptions:0];
    for (NSUInteger i = 0; i * 800 < text.length; ++i)
        os_log(log, "image %d %lu %{public}@", count, (unsigned long)i, [text substringWithRange:NSMakeRange(i * 800, MIN(800ul, text.length - i * 800))]);
}
#endif

@end
