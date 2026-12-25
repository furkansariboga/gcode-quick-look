#import <Cocoa/Cocoa.h>

NS_ASSUME_NONNULL_BEGIN

typedef NS_ENUM(NSInteger, GQLTool) { GQLToolRotate, GQLToolMove, GQLToolZoom };

// Shows a G-code file, with zoom, move and rotate for a mouse and a trackpad.
@interface GQLViewerView : NSView

// Loads in the background and shows a spinner, or a message if it fails.
// `completion` runs on the main thread, and not at all after a newer load.
- (void)loadURL:(NSURL *)url completion:(nullable void (^)(NSError *_Nullable error))completion;
- (void)cancel;
// Starts a load again that was cancelled before it finished.
- (void)resume;

@property(nonatomic) GQLTool tool;
// Shows the program up to a layer, or a part of a program without layers.
@property(nonatomic) NSInteger step;
@property(nonatomic, readonly) NSInteger stepCount;
@property(nonatomic) BOOL showsTravel;

// For tests.
@property(nonatomic, readonly) NSView *eventView;
@property(nonatomic, readonly) NSDictionary<NSString *, NSNumber *> *cameraState;
- (NSImage *)snapshot;

@end

NS_ASSUME_NONNULL_END
