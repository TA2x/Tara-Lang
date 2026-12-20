#ifndef TARA_H
#define TARA_H
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#ifdef _WIN32
#define TARA_EXPORT __declspec(dllexport)
#else
#define TARA_EXPORT __attribute__((visibility("default")))
#endif

#ifdef __cplusplus
extern "C" {
#endif
enum { TARA_ABI = 1, TARA_MAX_ARGS = 16, TARA_TEXT_CAPACITY = 4096 };
enum { TARA_OK = 0, TARA_ERROR = 1, TARA_TRAP = 2 };
enum {
    TARA_VOID = 0, TARA_INT = 1, TARA_FLOAT = 2, TARA_BOOL = 3,
    TARA_STRING = 4, TARA_I8 = 10, TARA_I16 = 11, TARA_I32 = 12,
    TARA_U8 = 14, TARA_U16 = 15, TARA_U32 = 16, TARA_U64 = 17,
    TARA_F32 = 19, TARA_CHAR = 20
};

typedef struct { const uint8_t *data; size_t len; } TaraBytes;
typedef struct {
    uint32_t version;
    TaraBytes package, name, params;
    uint8_t result, throws_error;
} TaraSignature;
typedef struct { uint64_t bits; TaraBytes text; } TaraArg;
typedef struct {
    uint64_t bits;
    size_t len;
    uint8_t text[TARA_TEXT_CAPACITY];
} TaraOutput;

typedef int32_t (*TaraCall)(const TaraArg *, TaraOutput *);
TARA_EXPORT TaraCall tara_resolve_v1(const TaraSignature *signature);

static inline int tara_equal(TaraBytes bytes, const void *data, size_t length) {
    return bytes.len == length && (!length || !memcmp(bytes.data, data, length));
}

static inline int tara_matches(const TaraSignature *s, const char *package,
        const char *name, const uint8_t *params, size_t count, uint8_t result,
        uint8_t throws_error) {
    return s->version == TARA_ABI && s->result == result &&
        s->throws_error == throws_error &&
        tara_equal(s->package, package, strlen(package)) &&
        tara_equal(s->name, name, strlen(name)) && tara_equal(s->params, params, count);
}

static inline int32_t tara_write(TaraOutput *out, const void *data, size_t len, int32_t status) {
    if (len > TARA_TEXT_CAPACITY) return TARA_TRAP;
    if (len) memcpy(out->text, data, len);
    out->len = len;
    return status;
}
#ifdef __cplusplus
}
#endif
#endif
