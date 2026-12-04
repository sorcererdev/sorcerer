#include <stdlib.h>

// Audit.
static void todo_helper(int value) {
    int limit = 0 /* hole limit: the largest value allowed */;
    abort(); /* hole body: what the helper does with value under limit */
}
