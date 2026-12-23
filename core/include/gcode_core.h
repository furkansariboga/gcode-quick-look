// The C interface of the Rust core. Nothing here throws or unwinds.
#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct GQLModel GQLModel;
typedef struct GQLCamera GQLCamera;

// Moves of one color, in the order of the program.
typedef struct {
    const char *name;  // UTF-8. Empty: not in the legend
    uint8_t rgb[3];
    bool travel;              // lines, that the user can hide; otherwise triangles
    const uint32_t *indices;  // into positions, or into lines for travel moves
    size_t indexCount;
    const uint32_t *ends;  // for each step, how many indices there are up to it
} GQLGroup;

// Borrowed from the model: valid until gql_model_free. Lengths are in millimeters.
typedef struct {
    const float *positions;  // x y z, relative to the center
    const float *normals;    // x y z
    size_t vertexCount;
    const float *lines;  // x y z
    size_t lineVertexCount;
    const GQLGroup *groups;
    size_t groupCount;
    const float *steps;  // the height at each step of the slider
    size_t stepCount;
    size_t layerCount;  // 0: unknown
    bool layers;        // the steps are layers, otherwise parts of the program
    bool print;         // for a 3D printer, otherwise CNC
    double size[3];
    const char *unit;  // UTF-8: "mm", "in" or empty
    const char *note;  // UTF-8: what the picture doesn't show, or empty
    double filament;   // 0: unknown
    double time;       // seconds, 0: unknown
    float tube;        // not 0: the radius of the lines, only to make them visible
    uint64_t moves;
} GQLModelView;

// Can be called on any thread.
typedef bool (*GQLCancelled)(void *context);

typedef enum { GQLLoaded = 0, GQLFailed = 1, GQLCancelledByCaller = 2 } GQLStatus;

// Blocks. `thumbnail` reads less, for a small picture. On GQLFailed, `error`
// holds a sentence for the user.
GQLStatus gql_model_load(const char *path, bool thumbnail, GQLCancelled cancelled, void *context, GQLModel **model, char *error,
                         size_t errorSize);
void gql_model_view(const GQLModel *model, GQLModelView *view);
void gql_model_free(GQLModel *model);
// Draws into width * height premultiplied RGBA pixels, top row first.
bool gql_model_thumbnail(const GQLModel *model, uint32_t width, uint32_t height, uint8_t *pixels, size_t size);

typedef enum { GQLViewIso, GQLViewFront, GQLViewBack, GQLViewLeft, GQLViewRight, GQLViewTop, GQLViewBottom } GQLStandardView;

// Screen coordinates are in points from the center of the view, y pointing up.
GQLCamera *gql_camera_new(void);
void gql_camera_free(GQLCamera *camera);
void gql_camera_set_model(GQLCamera *camera, const GQLModel *model);
/// Controls cover `side` of the width at the left and the right. A fitted model stays clear of them.
void gql_camera_set_viewport(GQLCamera *camera, double width, double height, double side);
void gql_camera_set_standard_view(GQLCamera *camera, GQLStandardView view);
void gql_camera_fit(GQLCamera *camera);
// Decides what the next rotations turn around: the surface under the pointer
// when the model is enlarged, otherwise its center.
void gql_camera_begin_rotation(GQLCamera *camera, const GQLModel *model, double x, double y);
void gql_camera_rotate(GQLCamera *camera, double dx, double dy);
void gql_camera_roll(GQLCamera *camera, double radians);
void gql_camera_pan(GQLCamera *camera, double dx, double dy);
void gql_camera_zoom(GQLCamera *camera, double factor, double x, double y);

typedef struct {
    double quaternion[4];  // x y z w
    double eye[3];
    double halfHeight;  // of the visible area, in model units
    double nearPlane, farPlane;
    double radius;
    double magnification;  // about 1 when the model fits
} GQLCameraState;
void gql_camera_state(const GQLCamera *camera, GQLCameraState *state);

#ifdef __cplusplus
}
#endif
