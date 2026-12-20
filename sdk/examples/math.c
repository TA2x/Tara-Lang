#include "../tara.h"
#include <math.h>

static int32_t square_root(const TaraArg *args, TaraOutput *out) {
    double value;
    memcpy(&value, &args[0].bits, sizeof(value));
    if (value < 0) {
        static const char message[] = "Square root requires a nonnegative number";
        return tara_write(out, message, sizeof(message) - 1, TARA_ERROR);
    }
    double root = sqrt(value);
    memcpy(&out->bits, &root, sizeof(root));
    return TARA_OK;
}

TARA_EXPORT TaraCall tara_resolve_v1(const TaraSignature *s) {
    static const uint8_t params[] = { TARA_FLOAT };
    if (tara_matches(s, "math", "sqrt", params, 1, TARA_FLOAT, 1)) {
        return square_root;
    }
    return NULL;
}
