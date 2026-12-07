#include <cstdint>
#include <iostream>
struct Sample { char bytes[24]; std::uint32_t count; std::uint64_t marker; };
__attribute__((noinline)) int inspect_sample(int n) {
    Sample sample{{'A'}, static_cast<std::uint32_t>(n), 42};
    std::cout << sample.bytes[0] << '\n';
    return sample.count;
}
int main() { inspect_sample(7); }
