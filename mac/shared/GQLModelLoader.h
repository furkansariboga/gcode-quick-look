#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>

#include "gcode_core.h"

NS_ASSUME_NONNULL_BEGIN

// An immutable model from the Rust core.
@interface GQLLoadedModel : NSObject
@property(nonatomic, readonly) const GQLModel *handle;
@property(nonatomic, readonly) GQLModelView view;
// "40 × 30 × 20 mm", in the user's number format.
@property(nonatomic, readonly) NSString *sizeDescription;
// "100 layers  ·  2.88 m filament  ·  1 h 23 min", as far as it is known.
@property(nonatomic, readonly) NSString *factsDescription;

// Blocks. Returns nil when `cancelled` returned YES, or with an error.
// `thumbnail` is faster, for a small picture.
+ (nullable instancetype)modelWithContentsOfURL:(NSURL *)url
                                      thumbnail:(BOOL)thumbnail
                                      cancelled:(nullable BOOL (^)(void))cancelled
                                          error:(NSError **)error;
- (nullable CGImageRef)newThumbnailWithWidth:(uint32_t)width height:(uint32_t)height CF_RETURNS_RETAINED;
@end

NS_ASSUME_NONNULL_END
