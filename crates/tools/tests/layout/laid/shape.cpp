#include "a.h"
namespace a::b {
template<typename T, class = std::enable_if_t<(sizeof(T)>4)>>
class Shape final : public Base<T>, private Other {
public:
    explicit Shape(int x = 1) : x_(x), y_{2}{}
    ~Shape() = default;
    bool operator<(const Shape&o) const&noexcept { return x_ < o.x_; }
    Shape&operator=(Shape&&) = delete;
    operator bool() const { return !!x_; }
private:
    int x_{0};
    std::map<std::string, std::vector<int>> m;
};
auto f = [&, x = 1](auto&&...args) mutable->int {
    return g(std::forward<decltype(args)>(args)...);
};
const char*raw = R"x(
  a "b" )" {
)x";
auto n = 1'000'000u << 3;
auto c = a <=> b;
if constexpr(a<b&&c>d) {
    x->*y = z;
}
[[nodiscard]] int h(int a,
    int b);
}
