#import "GQLScene.h"

// The data stays in the model, which the block keeps alive. No copies.
static NSData *borrow(GQLLoadedModel *owner, const void *bytes, size_t length) {
    return [[NSData alloc] initWithBytesNoCopy:(void *)bytes
                                        length:length
                                   deallocator:^(void *, NSUInteger) { (void)owner; }];
}

static SCNGeometrySource *vectors(NSData *data, SCNGeometrySourceSemantic semantic) {
    return [SCNGeometrySource geometrySourceWithData:data
                                            semantic:semantic
                                         vectorCount:(NSInteger)(data.length / 12)
                                     floatComponents:YES
                                 componentsPerVector:3
                                   bytesPerComponent:4
                                          dataOffset:0
                                          dataStride:12];
}

static SCNMaterial *material(const GQLGroup &g) {
    SCNMaterial *m = [SCNMaterial material];
    m.diffuse.contents = [NSColor colorWithSRGBRed:g.rgb[0] / 255.0 green:g.rgb[1] / 255.0 blue:g.rgb[2] / 255.0 alpha:1];
    if (g.travel) {
        m.lightingModelName = SCNLightingModelConstant;
    } else {
        m.lightingModelName = SCNLightingModelBlinn;
        m.specular.contents = [NSColor colorWithSRGBRed:0.16 green:0.16 blue:0.16 alpha:1];
        m.shininess = 0.3;
        m.doubleSided = YES;  // printed lines are open at the bottom
    }
    return m;
}

@implementation GQLPathScene {
    GQLLoadedModel *_model;
    SCNNode *_travel;
    SCNGeometry *_solid;
    NSArray<SCNGeometryElement *> *_elements;
    // One for each element.
    NSArray<SCNMaterial *> *_materials;
    NSMutableArray<NSNumber *> *_groups;
}

- (instancetype)initWithModel:(GQLLoadedModel *)model {
    if (!(self = [super init])) return nil;
    _model = model;
    _node = [SCNNode node];
    _groups = [NSMutableArray array];
    GQLModelView v = model.view;
    NSMutableArray<SCNGeometryElement *> *all = [NSMutableArray array];
    NSMutableArray<SCNMaterial *> *allMaterials = [NSMutableArray array];
    for (int travel = 0; travel < 2; ++travel) {
        NSMutableArray<SCNGeometryElement *> *elements = [NSMutableArray array];
        NSMutableArray<SCNMaterial *> *materials = [NSMutableArray array];
        for (size_t i = 0; i < v.groupCount; ++i) {
            const GQLGroup &g = v.groups[i];
            if (g.travel != (travel == 1) || g.indexCount == 0) continue;
            [elements addObject:[SCNGeometryElement geometryElementWithData:borrow(model, g.indices, g.indexCount * 4)
                                                              primitiveType:g.travel ? SCNGeometryPrimitiveTypeLine : SCNGeometryPrimitiveTypeTriangles
                                                             primitiveCount:(NSInteger)(g.indexCount / (g.travel ? 2 : 3))
                                                              bytesPerIndex:4]];
            [materials addObject:material(g)];
            [_groups addObject:@(i)];
        }
        if (elements.count == 0) continue;
        NSArray *sources = travel ? @[ vectors(borrow(model, v.lines, v.lineVertexCount * 12), SCNGeometrySourceSemanticVertex) ]
                                  : @[ vectors(borrow(model, v.positions, v.vertexCount * 12), SCNGeometrySourceSemanticVertex),
                                       vectors(borrow(model, v.normals, v.vertexCount * 12), SCNGeometrySourceSemanticNormal) ];
        SCNGeometry *geometry = [SCNGeometry geometryWithSources:sources elements:elements];
        geometry.materials = materials;
        SCNNode *node = [SCNNode nodeWithGeometry:geometry];
        [_node addChildNode:node];
        if (travel) _travel = node;
        else _solid = geometry;
        [all addObjectsFromArray:elements];
        [allMaterials addObjectsFromArray:materials];
    }
    _elements = all;
    _materials = allMaterials;
    if (v.tube > 0 && _solid) {
        // Moves the surface along its normal, to make the lines thinner or thicker.
        _solid.shaderModifiers = @{SCNShaderModifierEntryPointGeometry : @"uniform float grow;\n_geometry.position.xyz += _geometry.normal * grow;"};
        [_solid setValue:@0.0f forKey:@"grow"];
    }
    _step = (NSInteger)v.stepCount;
    _hasTravel = _travel != nil;
    // A print has too many travel moves to see the object behind them.
    self.showsTravel = !v.print || !_solid;
    return self;
}

- (void)setStep:(NSInteger)step {
    GQLModelView v = _model.view;
    _step = MAX(1, MIN((NSInteger)v.stepCount, step));
    [SCNTransaction begin];
    SCNTransaction.disableActions = YES;
    for (NSUInteger i = 0; i < _elements.count; ++i) {
        const GQLGroup &g = v.groups[_groups[i].unsignedIntegerValue];
        NSUInteger count = g.ends[_step - 1] / (g.travel ? 2 : 3);
        // An empty range would mean everything.
        _elements[i].primitiveRange = NSMakeRange(0, MAX(count, 1u));
        _materials[i].transparency = count > 0 ? 1 : 0;
        _materials[i].writesToDepthBuffer = count > 0;
    }
    [SCNTransaction commit];
}

- (void)setShowsTravel:(BOOL)shows {
    _showsTravel = shows;
    _travel.hidden = !shows;
}

- (void)setTubeRadius:(double)radius {
    float tube = _model.view.tube;
    if (tube > 0) [_solid setValue:@((float)MIN(radius, tube * 3.0) - tube) forKey:@"grow"];
}

@end
