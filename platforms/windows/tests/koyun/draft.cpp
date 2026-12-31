#include "../../common/KoyunDraft.h"
#include <iostream>
#define CHECK(x) do { if (!(x)) { std::cerr << "FAIL line " << __LINE__ << ": " #x "\n"; return 1; } } while (0)
using namespace koyun;
int main() {
  DraftMessage m{123456789012ull, 7, 42, draft_commit, -1200, 340, L"样品|周四寄出，3 个"};
  const auto back = parse_draft(encode_draft(m));
  CHECK(back && back->client == m.client && back->focus == 7 && back->revision == 42 && back->flags == draft_commit);
  CHECK(back->x == -1200 && back->y == 340 && back->text == m.text);
  m.text.clear();
  CHECK(parse_draft(encode_draft(m)) && parse_draft(encode_draft(m))->text.empty());
  for (const wchar_t *bad : {L"", L"KoyunDraft|", L"KoyunDraft|1|2|3|0|5|6", L"KoyunDraft|0|2|3|0|5|6|a", L"KoyunDraft|1|0|3|0|5|6|a",
                             L"KoyunDraft|1|2|0|0|5|6|a", L"KoyunDraft|1|2|65536|0|5|6|a", L"KoyunDraft|1|2|3|9|5|6|a",
                             L"KoyunDraft|1|-2|3|0|5|6|a", L"KoyunDraft|1|2|3|0|5|9999999|a", L"KoyunDraft|99999999999999999999999|2|3|0|5|6|a",
                             L"KoyunDraft|1|2|3|0|5|6|a\nb", L"KoyunDraft|1|2|3|0|-|6|a", L"KeySound|1|2|3"})
    CHECK(!parse_draft(bad));
  m.text.assign(max_draft_units, L'字');
  CHECK(parse_draft(encode_draft(m)) && encode_draft(m).size() * 2 <= max_draft_message_bytes);
  m.text.push_back(L'字');
  CHECK(!parse_draft(encode_draft(m)));
  CHECK(next_revision(0) == 1 && next_revision(65535) == 1 && next_revision(9) == 10);

  CHECK(clean_draft(L"a\r\nb", 0) == L"a  b" && clean_draft(L"abc", max_draft_units - 2) == L"ab" && clean_draft(L"abc", max_draft_units).empty());
  std::wstring pair{L'好', wchar_t(0xD83D), wchar_t(0xDE00)};
  CHECK(clean_draft(pair, max_draft_units - 2) == L"好");
  erase_last_character(pair);
  CHECK(pair == L"好");
  erase_last_character(pair);
  erase_last_character(pair);
  CHECK(pair.empty());

  DraftKeyState empty, typing;
  typing.draft_empty = false;
  CHECK(draft_key('3', L'3', empty) == DraftKey::Append && draft_key(0x20, L' ', empty) == DraftKey::None);
  CHECK(draft_key(0x0D, L'\r', empty) == DraftKey::None && draft_key(0x08, L'\b', empty) == DraftKey::None);
  auto english = empty;
  english.chinese = false;
  CHECK(draft_key('A', L'a', english) == DraftKey::None);
  english.draft_empty = false;
  CHECK(draft_key('A', L'a', english) == DraftKey::Append);
  CHECK(draft_key(0x0D, L'\r', typing) == DraftKey::Commit && draft_key(0x20, L' ', typing) == DraftKey::Append);
  CHECK(draft_key(0x08, L'\b', typing) == DraftKey::Backspace && draft_key(0x1B, 0x1b, typing) == DraftKey::Cancel);
  CHECK(draft_key(0x25, 0, typing) == DraftKey::Swallow && draft_key(0x25, 0, empty) == DraftKey::None);
  CHECK(draft_key(0x70, 0, typing) == DraftKey::None && draft_key(0x09, L'\t', typing) == DraftKey::None);
  typing.shift = true;
  CHECK(draft_key(0x0D, L'\r', typing) == DraftKey::Original);
  typing.shortcut = true;
  CHECK(draft_key(0x0D, L'\r', typing) == DraftKey::None && draft_key('V', L'v', typing) == DraftKey::None);

  const Box work{0, 0, 1920, 1040};
  auto b = place_float(500, 300, 20, 400, 80, 6, work, std::nullopt, std::nullopt);
  CHECK(b.left == 500 && b.top == 306);
  // 候选窗占了字的下面：排到它下面；它收起后不跳回来。
  const Box list{500, 304, 800, 420};
  const auto moved = place_float(500, 300, 20, 400, 80, 6, work, list, b);
  CHECK(moved.top == 426);
  CHECK(place_float(520, 300, 20, 400, 100, 6, work, std::nullopt, moved).top == 426);
  // 聊天框贴着屏幕底：放到字的上面，候选窗也在上面时再往上。
  b = place_float(1800, 1030, 20, 400, 80, 6, work, std::nullopt, std::nullopt);
  CHECK(b.bottom == 1004 && b.right == 1920);
  const Box above{1700, 850, 1910, 1005};
  CHECK(place_float(1800, 1030, 20, 400, 80, 6, work, above, b).bottom == 844);
  // 在上面时，译文变长往上长。
  CHECK(place_float(1800, 1030, 20, 400, 120, 6, work, std::nullopt, b).bottom == 1004);
  // 换了位置（另一个输入框）就跟过去。
  CHECK(place_float(100, 900, 20, 400, 80, 6, work, std::nullopt, Box{1400, 924, 1800, 1004}).left == 100);
  std::cout << "koyun draft ok\n";
}
