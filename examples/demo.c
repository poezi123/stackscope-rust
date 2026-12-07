#include <stdio.h>
#include <stdint.h>
__attribute__((noinline)) int demo(int seed) {
    char buffer[40] = {0};
    int counter = seed;
    uint64_t marker = 0x1122334455667788ULL;
    buffer[0] = 'A';
    printf("%c %d %llx\n", buffer[0], counter, (unsigned long long)marker);
    return counter + buffer[0];
}
int main(void) { return demo(7); }
