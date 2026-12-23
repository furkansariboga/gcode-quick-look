#import <SceneKit/SceneKit.h>

#import "GQLModelLoader.h"

NS_ASSUME_NONNULL_BEGIN

// The drawing of a tool path, which can stop at any step.
@interface GQLPathScene : NSObject
@property(nonatomic, readonly) SCNNode *node;
// How many steps are visible, from 1 to the number of steps.
@property(nonatomic) NSInteger step;
@property(nonatomic, readonly) BOOL hasTravel;
@property(nonatomic) BOOL showsTravel;
// Paths without a real width keep their width on screen.
- (void)setTubeRadius:(double)radius;

// Can be called on any thread.
- (instancetype)initWithModel:(GQLLoadedModel *)model;
@end

NS_ASSUME_NONNULL_END
