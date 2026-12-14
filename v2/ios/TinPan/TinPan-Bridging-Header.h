// Tin Pan's own code (crates/tinpan-mobile, src/ios.rs). Text in and out is UTF-8 JSON; what comes back is
// freed with tinpan_free.
#include <stdint.h>

char *tinpan_request(const char *json);
char *tinpan_events(uint64_t wait_ms);
void tinpan_free(char *text);
