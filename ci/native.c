/* Boundary tests only. Deliberately return malformed values without violating
   the ABI's memory and lifetime contract. */
#include "../sdk/tara.h"

static int32_t invalid(const TaraArg *args, TaraOutput *out) {
    switch (args[0].bits) {
        case 0: out->text[0] = 255; out->len = 1; return TARA_OK;
        case 1: out->len = TARA_TEXT_CAPACITY + 1; return TARA_OK;
        case 2: return TARA_ERROR;
        default: return TARA_TRAP;
    }
}

static int32_t check_values(const TaraArg *args, TaraOutput *out) {
    if (args[0].bits != UINT64_MAX || args[1].bits != 255 ||
        args[2].bits != 0x3fc00000 || args[3].bits != 1 ||
        args[4].bits != 0x3c0 || args[5].bits != UINT64_MAX) {
        return TARA_TRAP;
    }
    out->bits = (uint64_t)-32768;
    return TARA_OK;
}

TARA_EXPORT TaraCall tara_resolve_v1(const TaraSignature *s) {
    static const uint8_t which[] = { TARA_INT };
    static const uint8_t types[] = { TARA_I8, TARA_U8, TARA_F32, TARA_BOOL, TARA_CHAR, TARA_U64 };
    if (tara_matches(s, "probe", "invalid", which, 1, TARA_STRING, 0)) {
        return invalid;
    }
    if (tara_matches(s, "probe", "checkValues", types, 6, TARA_I16, 0)) {
        return check_values;
    }
    return NULL;
}
