#pragma once
// 译文草稿：打开翻译后，本来要上屏的中文先攒在 TIP 里，由 Server 翻译并显示在浮窗里，按 Enter 才把译文写进应用。
// 两边共用的消息格式和按键规则，不依赖 Win32，可以在任何平台上测试。
#include <cstddef>
#include <cstdint>
#include <limits>
#include <optional>
#include <string>
#include <string_view>

namespace koyun {
// 一句话的上限。译文通过 2048 个 UTF-16 单元的语音通道送回，英文大约是中文的三倍长。
inline constexpr std::size_t max_draft_units = 500;
inline constexpr std::size_t max_draft_message_bytes = 2048;
inline constexpr std::wstring_view draft_verb = L"KoyunDraft|";
// Server 送回这一个字符代替译文：用户用鼠标点了“取消”。
inline constexpr wchar_t draft_cancelled = L'\x1b';
// 放在文字前面：这是用户用鼠标点的，正拼到一半的字母丢掉也要填。
inline constexpr wchar_t draft_clicked = L'\x02';

enum DraftFlags : std::uint32_t {
  // 用户按了 Enter：译文一到就填进去。
  draft_commit = 1,
  // 语音还在说，只显示，不翻译。
  draft_partial = 2,
};

struct DraftMessage {
  std::uint64_t client = 0;
  std::uint64_t focus = 0;
  // 每次改动加一，从不为 0；译文按它对号，过期的译文 TIP 不收。
  std::uint16_t revision = 0;
  std::uint32_t flags = 0;
  // 光标下沿，物理像素。
  std::int32_t x = 0;
  std::int32_t y = 0;
  // 空表示草稿结束，收起浮窗。
  std::wstring text;
};

inline std::uint16_t next_revision(std::uint16_t value) {
  return value == (std::numeric_limits<std::uint16_t>::max)() ? 1 : static_cast<std::uint16_t>(value + 1);
}

inline std::wstring encode_draft(const DraftMessage &m) {
  std::wstring out(draft_verb);
  for (const auto &field : {std::to_wstring(m.client), std::to_wstring(m.focus), std::to_wstring(m.revision),
                            std::to_wstring(m.flags), std::to_wstring(m.x), std::to_wstring(m.y)})
    out += field + L"|";
  return out + m.text;
}

// 来自任何本机进程的不可信输入：字段逐个校验，文字里不许有控制字符。
inline std::optional<DraftMessage> parse_draft(std::wstring_view text) {
  if (text.substr(0, draft_verb.size()) != draft_verb)
    return std::nullopt;
  text.remove_prefix(draft_verb.size());
  std::uint64_t values[6] = {};
  bool negative[6] = {};
  for (int i = 0; i < 6; ++i) {
    const auto end = text.find(L'|');
    if (end == std::wstring_view::npos)
      return std::nullopt;
    auto field = text.substr(0, end);
    text.remove_prefix(end + 1);
    if (i >= 4 && !field.empty() && field.front() == L'-') {
      negative[i] = true;
      field.remove_prefix(1);
    }
    if (field.empty())
      return std::nullopt;
    for (const wchar_t c : field) {
      if (c < L'0' || c > L'9')
        return std::nullopt;
      const auto digit = static_cast<std::uint64_t>(c - L'0');
      if (values[i] > ((std::numeric_limits<std::uint64_t>::max)() - digit) / 10)
        return std::nullopt;
      values[i] = values[i] * 10 + digit;
    }
  }
  constexpr std::uint64_t max_coordinate = 1000000;
  if (!values[0] || !values[1] || !values[2] || values[2] > 0xFFFF || values[3] > (draft_commit | draft_partial) ||
      values[4] > max_coordinate || values[5] > max_coordinate || text.size() > max_draft_units)
    return std::nullopt;
  for (const wchar_t c : text)
    if (c < 0x20 || c == 0x7f)
      return std::nullopt;
  const auto coordinate = [&](int i) {
    const auto v = static_cast<std::int32_t>(values[i]);
    return negative[i] ? -v : v;
  };
  return DraftMessage{values[0], values[1], static_cast<std::uint16_t>(values[2]),
                      static_cast<std::uint32_t>(values[3]), coordinate(4), coordinate(5), std::wstring(text)};
}

// 要进草稿的文字：控制字符换成空格，超出上限的部分不要，也不切断代理对。
inline std::wstring clean_draft(std::wstring_view text, std::size_t used) {
  std::wstring out;
  for (const wchar_t c : text)
    out.push_back(c < 0x20 || c == 0x7f ? L' ' : c);
  const auto room = used >= max_draft_units ? 0 : max_draft_units - used;
  if (out.size() > room)
    out.resize(room);
  if (!out.empty() && (out.back() & 0xFC00) == 0xD800)
    out.pop_back();
  return out;
}

inline void erase_last_character(std::wstring &text) {
  if (text.empty())
    return;
  const bool low = (text.back() & 0xFC00) == 0xDC00;
  text.pop_back();
  if (low && !text.empty() && (text.back() & 0xFC00) == 0xD800)
    text.pop_back();
}

enum class DraftKey { None, Append, Commit, Original, Backspace, Cancel, Swallow };

struct DraftKeyState {
  bool draft_empty = true;
  bool chinese = true;
  bool shift = false;
  // Ctrl、Alt 或 Win 按着（AltGr 打出的字符不算）。
  bool shortcut = false;
};

// 没在组字时，一个输入法本来要放给应用的键在翻译状态下做什么。code 是虚拟键码。
inline DraftKey draft_key(std::uint32_t code, wchar_t wch, const DraftKeyState &s) {
  if (s.shortcut)
    return DraftKey::None;
  const bool printable = wch >= 0x20 && wch != 0x7f;
  if (s.draft_empty)
    // 英文状态下从头打的是英文，原样进应用；开头的空格也是。
    return s.chinese && printable && wch != L' ' ? DraftKey::Append : DraftKey::None;
  switch (code) {
  case 0x0D: return s.shift ? DraftKey::Original : DraftKey::Commit;
  case 0x08: return DraftKey::Backspace;
  case 0x1B: return DraftKey::Cancel;
  // PageUp、PageDown、End、Home、四个方向键、Delete：光标在应用里，不能在用户没看见时挪走。
  case 0x21: case 0x22: case 0x23: case 0x24: case 0x25: case 0x26: case 0x27: case 0x28: case 0x2E:
    return DraftKey::Swallow;
  default: return printable ? DraftKey::Append : DraftKey::None;
  }
}

struct Box {
  long left = 0, top = 0, right = 0, bottom = 0;
  bool overlaps(const Box &o) const { return left < o.right && o.left < right && top < o.bottom && o.top < bottom; }
  bool inside(const Box &o) const { return left >= o.left && top >= o.top && right <= o.right && bottom <= o.bottom; }
};

// 浮窗放哪：优先在正在打的字下面；候选窗挡着就放到候选窗下面，都放不下再放到字的上面。已经显示着又没挡住东西就不动，免得一边打字一边跳。
inline Box place_float(long x, long y, long line, long width, long height, long gap, const Box &work,
                       const std::optional<Box> &candidates, const std::optional<Box> &current) {
  const Box caret{x - 1, y - line, x + 1, y};
  const auto ok = [&](const Box &b) { return b.inside(work) && !b.overlaps(caret) && !(candidates && b.overlaps(*candidates)); };
  auto left = x;
  if (left + width > work.right) left = work.right - width;
  if (left < work.left) left = work.left;
  const auto at = [&](long top) { return Box{left, top, left + width, top + height}; };
  if (current) {
    // 译文变长时朝远离光标的方向长。
    const Box same = current->top >= y ? Box{current->left, current->top, current->left + width, current->top + height}
                                       : Box{current->left, current->bottom - height, current->left + width, current->bottom};
    if (current->left <= x + width && x - width <= current->left && ok(same))
      return same;
  }
  const Box tries[] = {at(y + gap), candidates ? at(candidates->bottom + gap) : at(y + gap), at(y - line - gap - height),
                       candidates ? at(candidates->top - gap - height) : at(y - line - gap - height)};
  for (const auto &b : tries)
    if (ok(b))
      return b;
  auto last = at(y + gap);
  if (last.bottom > work.bottom)
    last = at((work.bottom - height) > work.top ? work.bottom - height : work.top);
  return last;
}
} // namespace koyun
