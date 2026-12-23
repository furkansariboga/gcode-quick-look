#import "GQLModelLoader.h"

#import <CoreGraphics/CoreGraphics.h>

static bool isCancelled(void *context) {
    return ((__bridge BOOL (^)(void))context)();
}

@implementation GQLLoadedModel {
    GQLModel *_model;
}

+ (instancetype)modelWithContentsOfURL:(NSURL *)url thumbnail:(BOOL)thumbnail cancelled:(BOOL (^)(void))cancelled error:(NSError **)error {
    char message[512] = "";
    GQLModel *model = nullptr;
    BOOL scoped = [url startAccessingSecurityScopedResource];
    GQLStatus status = gql_model_load(url.fileSystemRepresentation, thumbnail, cancelled ? isCancelled : nullptr,
                                      (__bridge void *)cancelled, &model, message, sizeof message);
    if (scoped) [url stopAccessingSecurityScopedResource];
    if (status != GQLLoaded) {
        if (error) {
            NSString *text = @(message) ?: @"The file can't be read.";
            *error = status == GQLCancelledByCaller
                         ? [NSError errorWithDomain:NSCocoaErrorDomain code:NSUserCancelledError userInfo:nil]
                         : [NSError errorWithDomain:NSCocoaErrorDomain
                                               code:NSFileReadCorruptFileError
                                           userInfo:@{NSLocalizedDescriptionKey : text}];
        }
        return nil;
    }
    GQLLoadedModel *result = [[self alloc] init];
    result->_model = model;
    gql_model_view(model, &result->_view);
    return result;
}

- (void)dealloc {
    gql_model_free(_model);
}

- (const GQLModel *)handle {
    return _model;
}

static NSString *number(double value, NSUInteger digits) {
    NSNumberFormatter *format = [[NSNumberFormatter alloc] init];
    format.numberStyle = NSNumberFormatterDecimalStyle;
    format.maximumFractionDigits = digits;
    return [format stringFromNumber:@(value)];
}

- (NSString *)sizeDescription {
    NSString *unit = @(_view.unit);
    double scale = [unit isEqual:@"in"] ? 1 / 25.4 : 1;
    double x = _view.size[0] * scale, y = _view.size[1] * scale, z = _view.size[2] * scale;
    double largest = MAX(x, MAX(y, z));
    NSUInteger digits = largest >= 1000 ? 1 : largest >= 10 ? 2 : 3;
    NSString *size = [NSString stringWithFormat:@"%@ × %@ × %@", number(x, digits), number(y, digits), number(z, digits)];
    return unit.length ? [size stringByAppendingFormat:@" %@", unit] : size;
}

- (NSString *)factsDescription {
    NSMutableArray<NSString *> *facts = [NSMutableArray array];
    if (_view.layerCount > 0) [facts addObject:[NSString stringWithFormat:_view.layerCount == 1 ? @"%@ layer" : @"%@ layers", number(_view.layerCount, 0)]];
    else if (!_view.print) [facts addObject:[NSString stringWithFormat:_view.moves == 1 ? @"%@ move" : @"%@ moves", number(_view.moves, 0)]];
    if (_view.filament > 0) [facts addObject:[number(_view.filament / 1000, _view.filament < 1e5 ? 2 : 0) stringByAppendingString:@" m filament"]];
    if (_view.time > 0 && _view.time < 1e8) {
        long minutes = lround(_view.time / 60);
        [facts addObject:minutes < 1 ? @"under 1 min"
                         : minutes < 60 ? [NSString stringWithFormat:@"%ld min", minutes]
                         : [NSString stringWithFormat:@"%ld h %ld min", minutes / 60, minutes % 60]];
    }
    return [facts componentsJoinedByString:@"  ·  "];
}

- (CGImageRef)newThumbnailWithWidth:(uint32_t)width height:(uint32_t)height {
    NSMutableData *pixels = [NSMutableData dataWithLength:(size_t)width * height * 4];
    if (!gql_model_thumbnail(_model, width, height, (uint8_t *)pixels.mutableBytes, pixels.length)) return nil;
    CGDataProviderRef provider = CGDataProviderCreateWithCFData((__bridge CFDataRef)pixels);
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGImageRef image = CGImageCreate(width, height, 8, 32, (size_t)width * 4, space,
                                     (CGBitmapInfo)kCGImageAlphaPremultipliedLast, provider, nullptr, true, kCGRenderingIntentDefault);
    CGColorSpaceRelease(space);
    CGDataProviderRelease(provider);
    return image;
}

@end
