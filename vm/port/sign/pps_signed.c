#include "pps_signed.h"

#include "pps_sign.h"

int pps_signed_is_container(const uint8_t *data, size_t size)
{
    return data != NULL && size >= 4u && data[0] == 'P' && data[1] == 'P' && data[2] == 'S' && data[3] == 'G';
}

int pps_signed_open(const uint8_t *data, size_t size, const uint8_t *pub, const uint8_t **body, size_t *body_len)
{
    uint32_t n;

    if (!pps_signed_is_container(data, size)) {
        return PPS_SIGNED_NOT_SIGNED;
    }
    if (size < PPS_SIGNED_HEADER + PPS_SIGN_SIG_SIZE || data[4] != 1 || data[5] != 0 || data[6] != 0 || data[7] != 0) {
        return PPS_SIGNED_BAD_FORMAT;
    }
    n = (uint32_t)data[8] | ((uint32_t)data[9] << 8) | ((uint32_t)data[10] << 16) | ((uint32_t)data[11] << 24);
    if ((size_t)n != size - PPS_SIGNED_HEADER - PPS_SIGN_SIG_SIZE) {
        return PPS_SIGNED_BAD_FORMAT;
    }
    if (!pps_sign_verify(pub, data, PPS_SIGNED_HEADER + (size_t)n, data + PPS_SIGNED_HEADER + n)) {
        return PPS_SIGNED_BAD_SIG;
    }
    *body = data + PPS_SIGNED_HEADER;
    *body_len = (size_t)n;
    return PPS_SIGNED_OK;
}
