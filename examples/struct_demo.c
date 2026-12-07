#include <stdint.h>
#include <stdio.h>

struct Sample {
    char text[24];
    uint32_t count;
    uint64_t stamp;
};

__attribute__((noinline)) int struct_demo(uint32_t n) {
    struct Sample sample = {"example", n, 123};
    printf("%s: %u\n", sample.text, sample.count);
    return (int)(sample.count + sample.stamp);
}
int main(void) { struct_demo(7); return 0; }
