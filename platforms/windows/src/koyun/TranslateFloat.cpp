#include "TranslateFloat.h"
#include "../../compat/WindowsDpi.h"
#include "../../compat/WindowsVersion.h"
#include "ProcessImageName.h"
#include "../../../../shared/contracts/msime_edition.h"
#include <algorithm>
#include <cmath>
#include <filesystem>
#include <stdexcept>
#include <wrl/client.h>

namespace koyun {
namespace {
using msime::windows::VoiceCompositionResult;
using DpiScope = msime::windows::compat::ThreadDpiScope;
// 设置窗口按这个类名找窗口，存完设置后发 kReload；koyun/translate/src-tauri/src/os.rs 里有同一份。
constexpr wchar_t kClassName[] = L"KoyunTranslateFloat";
constexpr UINT kToggle = WM_APP + 1;
constexpr UINT kWake = WM_APP + 2;
constexpr UINT kReload = WM_APP + 3;
constexpr UINT kHit = WM_APP + 4; // 测试用：这一点按下去是哪个动作
constexpr int kHotkey = 1;
constexpr wchar_t kCandidateClass[] = L"MSIME.Client.Preview.Candidates" MSIME_EDITION_NAME_SUFFIX;
constexpr wchar_t kRegistry[] = L"Software\\Koyun\\Keyboard";
constexpr wchar_t kRegistryValue[] = L"TranslateMode";
constexpr const wchar_t *kFont = L"Microsoft YaHei UI";
// 停下来这么久才翻译，免得每个字都花一次钱。按 Enter 不等。
constexpr std::uint64_t kPause = 650;
constexpr std::size_t kMaxTranslation = 2047; // 通道上限 2048，留一个给“鼠标点的”标记

// koyun_translate.dll 的接口，见 koyun/translate/crates/ime/src/lib.rs。
enum Status { kDone = 0, kFailed = 1, kNeedsSetup = 2, kCancelled = 3, kAppDisabled = 4 };
enum Text { kPartial = 0, kResult = 1, kMessage = 2, kLanguage = 3, kFinished = 100 };
struct Library {
  using Sink = void (*)(void *, int, const char16_t *, std::size_t);
  int (*translate)(const wchar_t *, std::size_t, const wchar_t *, std::size_t, const void *, Sink, void *) = nullptr;
  void (*remember)(const wchar_t *, std::size_t, const wchar_t *, std::size_t, const wchar_t *, std::size_t) = nullptr;
  std::uint32_t (*hotkey)() = nullptr;
  int (*app_disabled)(const wchar_t *, std::size_t) = nullptr;
  Library() {
    wchar_t path[MAX_PATH]{};
    const DWORD length = GetModuleFileNameW(nullptr, path, MAX_PATH);
    if (!length || length >= MAX_PATH)
      return;
    const auto file = std::filesystem::path(path).parent_path() / L"koyun_translate.dll";
    const HMODULE module = LoadLibraryExW(file.c_str(), nullptr, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!module)
      return;
    translate = reinterpret_cast<decltype(translate)>(reinterpret_cast<void *>(GetProcAddress(module, "koyun_translate")));
    remember = reinterpret_cast<decltype(remember)>(reinterpret_cast<void *>(GetProcAddress(module, "koyun_remember")));
    hotkey = reinterpret_cast<decltype(hotkey)>(reinterpret_cast<void *>(GetProcAddress(module, "koyun_hotkey")));
    app_disabled = reinterpret_cast<decltype(app_disabled)>(reinterpret_cast<void *>(GetProcAddress(module, "koyun_app_disabled")));
  }
};
const Library &library() {
  static const Library value;
  return value;
}
std::wstring wide(const std::string &text) {
  const int size = MultiByteToWideChar(CP_UTF8, 0, text.data(), static_cast<int>(text.size()), nullptr, 0);
  std::wstring out(static_cast<std::size_t>((std::max)(size, 0)), L'\0');
  if (size > 0)
    MultiByteToWideChar(CP_UTF8, 0, text.data(), static_cast<int>(text.size()), out.data(), size);
  return out;
}
bool read_mode() {
  DWORD value = 0, size = sizeof(value);
  return RegGetValueW(HKEY_CURRENT_USER, kRegistry, kRegistryValue, RRF_RT_REG_DWORD, nullptr, &value, &size) == ERROR_SUCCESS && value == 1;
}
void write_mode(bool on) {
  const DWORD value = on ? 1 : 0;
  (void)RegSetKeyValueW(HKEY_CURRENT_USER, kRegistry, kRegistryValue, REG_DWORD, &value, sizeof(value));
}
std::optional<Box> window_box(HWND window) {
  RECT r{};
  if (!window || !IsWindowVisible(window) || !GetWindowRect(window, &r) || r.right - r.left < 8 || r.bottom - r.top < 8)
    return std::nullopt;
  return Box{r.left, r.top, r.right, r.bottom};
}
// 点一下浮窗就收起了，手快连点的第二下会落到底下的应用里，把光标挪到刚填的字中间。
// 在原处留一块看不见的挡板，过了双击的时间就撤掉。
LRESULT CALLBACK shield_procedure(HWND window, UINT message, WPARAM w, LPARAM l) {
  if (message == WM_MOUSEACTIVATE)
    return MA_NOACTIVATE;
  if (message == WM_TIMER) {
    DestroyWindow(window);
    return 0;
  }
  return DefWindowProcW(window, message, w, l);
}
void shield(HWND over) {
  RECT r{};
  if (!GetWindowRect(over, &r))
    return;
  WNDCLASSEXW type{};
  type.cbSize = sizeof(type);
  type.lpfnWndProc = shield_procedure;
  type.hInstance = GetModuleHandleW(nullptr);
  type.hCursor = LoadCursorW(nullptr, MAKEINTRESOURCEW(32512));
  type.lpszClassName = L"KoyunTranslateShield";
  (void)RegisterClassExW(&type);
  const HWND window = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED, type.lpszClassName, L"", WS_POPUP,
                                      r.left, r.top, r.right - r.left, r.bottom - r.top, nullptr, nullptr, type.hInstance, nullptr);
  if (!window)
    return;
  // 全透明的窗口接不到鼠标，所以留 1/255。
  if (!SetLayeredWindowAttributes(window, 0, 1, LWA_ALPHA) || !SetTimer(window, 1, GetDoubleClickTime(), nullptr)) {
    DestroyWindow(window);
    return;
  }
  ShowWindow(window, SW_SHOWNOACTIVATE);
}
} // namespace

TranslateFloat::TranslateFloat(Callbacks callbacks) : callbacks_(std::move(callbacks)), enabled_(read_mode()) {
  DpiScope dpi;
  WNDCLASSEXW type{};
  type.cbSize = sizeof(type);
  type.lpfnWndProc = procedure;
  type.hInstance = GetModuleHandleW(nullptr);
  type.hCursor = LoadCursorW(nullptr, MAKEINTRESOURCEW(32649)); // 手形：两行和按钮都能点
  type.lpszClassName = kClassName;
  if (!RegisterClassExW(&type) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS)
    throw std::runtime_error("Translate float class unavailable");
  window_ = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | msime::windows::compat::no_redirection_bitmap_style(),
                            kClassName, L"Koyun 译文", WS_POPUP, 0, 0, 1, 1, nullptr, nullptr, type.hInstance, this);
  if (!window_)
    throw std::runtime_error("Translate float window unavailable");
  worker_ = std::thread([this] { work(); });
  (void)reload_settings();
}

TranslateFloat::~TranslateFloat() {
  cancel_job();
  {
    std::lock_guard lock(mutex_);
    stopping_ = true;
  }
  wake_.notify_all();
  if (worker_.joinable())
    worker_.join();
  if (window_) {
    UnregisterHotKey(window_, kHotkey);
    DestroyWindow(window_);
  }
}

// 返回 1 表示快捷键可用或没设，2 表示被别的程序占用。
LRESULT TranslateFloat::reload_settings() {
  UnregisterHotKey(window_, kHotkey);
  const std::uint32_t key = library().hotkey ? library().hotkey() : 0;
  hotkey_ = !key || RegisterHotKey(window_, kHotkey, (key >> 16) | MOD_NOREPEAT, key & 0xFFFF);
  if (callbacks_.mode_changed)
    callbacks_.mode_changed();
  return hotkey_ ? 1 : 2;
}

std::string TranslateFloat::hotkey_text() const {
  const std::uint32_t key = hotkey_ && library().hotkey ? library().hotkey() : 0, code = key & 0xFFFF;
  if (!code)
    return {};
  std::string text;
  for (const auto &[bit, name] : {std::pair{MOD_CONTROL, "Ctrl+"}, std::pair{MOD_ALT, "Alt+"}, std::pair{MOD_SHIFT, "Shift+"}, std::pair{MOD_WIN, "Win+"}})
    if ((key >> 16) & static_cast<std::uint32_t>(bit))
      text += name;
  return text + (code == VK_SPACE ? std::string("空格") : code >= VK_F1 ? "F" + std::to_string(code - VK_F1 + 1) : std::string(1, static_cast<char>(code)));
}

bool TranslateFloat::app_disabled(std::uint32_t pid) {
  const auto exe = wide(msime::windows::process_image_base_name(static_cast<DWORD>(pid)).value_or(""));
  return library().app_disabled && !exe.empty() && library().app_disabled(exe.data(), exe.size()) != 0;
}

void TranslateFloat::toggle() {
  set_enabled(!enabled_);
  if (!enabled_) {
    notice_ = {L"翻译关", L"打字翻译已关闭"};
    return;
  }
  // 开关总是有反应；开了却用不上的时候，说清楚下一步做什么。
  DWORD pid = 0;
  GetWindowThreadProcessId(GetForegroundWindow(), &pid);
  if (app_disabled(pid))
    notice_ = {L"翻译开 · 这个程序里已停用", L"打字翻译已打开，这个程序里已停用"};
  else if (!callbacks_.active())
    notice_ = {L"翻译开 · 按 Win+空格 切到 Koyun", L"打字翻译已打开，按 Win 加空格切到 Koyun 输入法"};
  else
    notice_ = {L"翻译开", L"打字翻译已打开"};
}

void TranslateFloat::set_enabled(bool on) {
  if (enabled_ == on)
    return;
  enabled_ = on;
  write_mode(on);
  if (callbacks_.mode_changed)
    callbacks_.mode_changed();
}

std::optional<TranslateFloat::Notice> TranslateFloat::take_notice() { return std::exchange(notice_, std::nullopt); }

void TranslateFloat::receive(DraftMessage message) {
  {
    std::lock_guard lock(mutex_);
    // 同一个输入框只有最新的一份有用。
    inbox_.erase(std::remove_if(inbox_.begin(), inbox_.end(), [&](const auto &old) { return old.first.client == message.client; }), inbox_.end());
    if (inbox_.size() < 16)
      inbox_.emplace_back(std::move(message), GetTickCount64());
  }
  if (window_)
    PostMessageW(window_, kWake, 0, 0);
}

// ---- 翻译线程

void TranslateFloat::sink(void *context, int kind, const char16_t *text, std::size_t length) {
  auto &[self, job] = *static_cast<std::pair<TranslateFloat *, unsigned> *>(context);
  {
    std::lock_guard lock(self->mutex_);
    auto &list = self->updates_;
    // 逐字传回时只留最新的全文。
    if (kind == kPartial && !list.empty() && list.back().kind == kPartial && list.back().job == job)
      list.pop_back();
    list.push_back({job, kind, std::wstring(reinterpret_cast<const wchar_t *>(text), length)});
  }
  PostMessageW(self->window_, kWake, 0, 0);
}

void TranslateFloat::work() {
  for (;;) {
    Work next;
    {
      std::unique_lock lock(mutex_);
      wake_.wait(lock, [&] { return stopping_ || !queue_.empty(); });
      if (stopping_)
        return;
      next = std::move(queue_.front());
      queue_.erase(queue_.begin());
      if (next.remember.empty()) {
        if (next.job != job_.load())
          continue;
        cancel_ = 0;
      }
    }
    const auto &api = library();
    if (!next.remember.empty()) {
      if (api.remember)
        api.remember(next.exe.data(), next.exe.size(), next.text.data(), next.text.size(), next.remember.data(), next.remember.size());
      continue;
    }
    std::pair<TranslateFloat *, unsigned> context{this, next.job};
    int status = kFailed;
    if (api.translate) {
      status = api.translate(next.exe.data(), next.exe.size(), next.text.data(), next.text.size(), &cancel_, sink, &context);
    } else {
      const std::u16string_view missing = u"缺少翻译组件，请重新安装 Koyun AI Keyboard";
      sink(&context, kMessage, missing.data(), missing.size());
    }
    const char16_t code = static_cast<char16_t>(status);
    sink(&context, kFinished, &code, 1);
  }
}

void TranslateFloat::cancel_job() {
  std::lock_guard lock(mutex_);
  ++job_;
  cancel_ = 1;
}

void TranslateFloat::begin() {
  phase_ = Phase::Working;
  translation_.clear();
  message_.clear();
  {
    std::lock_guard lock(mutex_);
    cancel_ = 1;
    queue_.erase(std::remove_if(queue_.begin(), queue_.end(), [](const Work &w) { return w.remember.empty(); }), queue_.end());
    queue_.push_back({++job_, exe_, draft_.text, {}});
  }
  wake_.notify_one();
}

// ---- 草稿状态

void TranslateFloat::reset() {
  cancel_job();
  draft_ = {};
  lease_.reset();
  lost_at_ = 0;
  phase_ = Phase::Idle;
  translation_.clear();
  message_.clear();
  committing_ = false;
  pending_.clear();
  sent_.clear();
  hide();
}

void TranslateFloat::apply(DraftMessage message, const FocusLease &lease) {
  if (message.text.empty()) {
    if (phase_ == Phase::Ready && !sent_.empty() && sent_ == translation_) {
      {
        std::lock_guard lock(mutex_);
        queue_.push_back({0, exe_, draft_.text, translation_});
      }
      wake_.notify_one();
    }
    reset();
    return;
  }
  const bool partial = (message.flags & draft_partial) != 0;
  const bool commit = (message.flags & draft_commit) != 0;
  const bool same = message.text == draft_.text && phase_ != Phase::Idle;
  if (!lease_ || lease_->transport.client != lease.transport.client) {
    placed_ = false;
    exe_ = wide(msime::windows::process_image_base_name(static_cast<DWORD>(lease.transport.client >> 32)).value_or(""));
  }
  const bool moved = message.x != draft_.x || message.y != draft_.y;
  lease_ = lease;
  lost_at_ = 0;
  // 光标挪了或窗口切回来时 TIP 会重发同一句：用户已经按下的 Enter 或点过的那一行还算数，刚才交出去的那份版本号旧了，TIP 没收，要再交一次。
  if (same && !sent_.empty())
    pending_ = sent_;
  sent_.clear();
  draft_ = std::move(message);
  committing_ = commit || (same && committing_);
  if (!same) {
    tries_ = 0;
    pending_.clear();
    cancel_job();
    // 旧译文先淡着留在那里，免得窗口忽大忽小；它已经不能填了。
    phase_ = Phase::Waiting;
    message_.clear();
  }
  if (!same || partial)
    due_at_ = partial ? UINT64_MAX : GetTickCount64() + kPause;
  if (commit && phase_ != Phase::Working && phase_ != Phase::Ready)
    begin(); // 按 Enter 就不等停顿；上次出错时也是重试。
  if (!placed_ || moved)
    sampled_ = {};
  show();
}

void TranslateFloat::drain_updates() {
  std::vector<Update> updates;
  {
    std::lock_guard lock(mutex_);
    updates.swap(updates_);
  }
  bool changed = false;
  for (auto &u : updates) {
    if (u.job != job_.load() || phase_ != Phase::Working)
      continue;
    changed = true;
    switch (u.kind) {
    case kPartial:
    case kResult:
      translation_ = std::move(u.text);
      break;
    case kMessage:
      message_ = std::move(u.text);
      break;
    case kLanguage:
      language_ = std::move(u.text);
      break;
    case kFinished: {
      const int status = u.text.empty() ? kFailed : u.text[0];
      if (status == kDone && translation_.size() > kMaxTranslation) {
        message_ = L"译文太长，填不进去，请分成几句";
        phase_ = Phase::Failed;
      } else if (status == kDone && !translation_.empty()) {
        phase_ = Phase::Ready;
      } else {
        phase_ = status == kNeedsSetup ? Phase::NeedsSetup : Phase::Failed;
        if (message_.empty())
          message_ = L"没有译出来";
        translation_.clear();
      }
      if (phase_ != Phase::Ready)
        committing_ = false;
      break;
    }
    }
  }
  if (changed && lease_)
    show();
}

void TranslateFloat::deliver() {
  if (!lease_ || pending_.empty())
    return;
  const auto result = callbacks_.deliver(*lease_, clicked_ ? draft_clicked + pending_ : pending_, static_cast<wchar_t>(draft_.revision));
  if (result == VoiceCompositionResult::Busy)
    return; // 下一轮再试
  committing_ = false;
  sent_ = std::exchange(pending_, {});
  sent_at_ = GetTickCount64();
  if (++tries_ > 1 || result != VoiceCompositionResult::Sent)
    note(result == VoiceCompositionResult::Sent ? "delivered again" : "delivery refused", draft_);
}

void TranslateFloat::tick() noexcept {
  if (failed_)
    return;
  try {
    step();
  } catch (...) {
    fail();
  }
}

// 画不出来就没法让用户看着译文确认：关掉翻译，输入法照常打字。
void TranslateFloat::fail() {
  failed_ = true;
  note("float failed", draft_);
  ShowWindow(window_, SW_HIDE);
  set_enabled(false);
}

void TranslateFloat::note(const char *what, const DraftMessage &m) const {
  if (callbacks_.log)
    callbacks_.log(std::string("Koyun draft ") + what + " client=" + std::to_string(m.client) + " focus=" + std::to_string(m.focus) +
                   " revision=" + std::to_string(m.revision) + " flags=" + std::to_string(m.flags) + " units=" + std::to_string(m.text.size()));
}

void TranslateFloat::step() {
  drain_updates();
  const auto now = GetTickCount64();
  std::vector<std::pair<DraftMessage, std::uint64_t>> inbox;
  {
    std::lock_guard lock(mutex_);
    inbox.swap(inbox_);
  }
  if (!inbox.empty()) {
    const auto focus = callbacks_.focus();
    for (auto &[message, at] : inbox) {
      if (focus && focus->transport.client == message.client && focus->token == message.focus) {
        note("accepted", message);
        apply(std::move(message), *focus);
      } else if (lease_ && lease_->transport.client == message.client && message.text.empty()) {
        reset();
      } else if (now - at < 1000) {
        // Server 正忙，或者焦点消息还在路上：等一下再认；这期间来了更新的就用更新的。
        std::lock_guard lock(mutex_);
        if (std::none_of(inbox_.begin(), inbox_.end(), [&](const auto &m) { return m.first.client == message.client; }))
          inbox_.emplace_back(std::move(message), at);
      } else {
        note(focus ? "dropped: other focus" : "dropped: no focus", message);
      }
    }
  }
  if (!lease_)
    return;
  if (callbacks_.focus_current(*lease_)) {
    lost_at_ = 0;
  } else if (!lost_at_) {
    lost_at_ = now;
    note("focus lost", draft_);
  } else if (now - lost_at_ > 200) {
    // 切到别的窗口：收起来，也不再填。译文留着，回来时 TIP 会重发草稿。
    committing_ = false;
    pending_.clear();
    sent_.clear();
    hide();
    return;
  }
  if (phase_ == Phase::Waiting && now >= due_at_) {
    begin();
    show();
  }
  if (committing_ && phase_ == Phase::Ready && pending_.empty()) {
    pending_ = translation_;
    tries_ = 0;
    clicked_ = false;
  } else if (pending_.empty() && !sent_.empty() && tries_ < 8 && now - sent_at_ >= 300) {
    pending_ = std::exchange(sent_, {});
  }
  deliver();
  // 候选窗开合时让位；它关掉一小会儿没再打开，就回到光标下面。
  if (waiting_since_ || IsWindowVisible(window_)) {
    const auto now_at = window_box(FindWindowW(kCandidateClass, nullptr));
    const auto same = [](const std::optional<Box> &a, const std::optional<Box> &b) {
      return a.has_value() == b.has_value() && (!a || (a->left == b->left && a->top == b->top && a->right == b->right && a->bottom == b->bottom));
    };
    if (!same(now_at, candidates_)) {
      candidates_ = now_at;
      settle_at_ = now_at ? 0 : now + 300;
      show();
    } else if (waiting_since_) {
      show();
    } else if (settle_at_ && now >= settle_at_) {
      settle_at_ = 0;
      placed_ = false;
      show();
    }
  }
}

// ---- 窗口

void TranslateFloat::hide() {
  placed_ = false;
  hover_ = pressed_ = Action::None;
  waiting_since_ = settle_at_ = 0;
  if (window_)
    ShowWindow(window_, SW_HIDE);
}

// 看光标旁边那一小块屏幕是深是浅，只在内存里取个中位数，看完就丢。
bool TranslateFloat::sample_background(POINT caret, long line) {
  // 只看光标所在的窗口里面，旁边别的窗口不算。先看光标右边，右边没地方就看左边。
  RECT around{caret.x + 3, caret.y - (std::max)(line, 8l), caret.x + 3 + line * 6, caret.y};
  if (RECT host{}; GetWindowRect(GetForegroundWindow(), &host)) {
    if (host.right - around.left < line * 2)
      around = {caret.x - 3 - line * 6, around.top, caret.x - 3, around.bottom};
    if (RECT inside{}; IntersectRect(&inside, &around, &host))
      around = inside;
  }
  const int width = around.right - around.left, height = around.bottom - around.top;
  const HDC screen = GetDC(nullptr);
  if (!screen)
    return light_;
  bool light = light_;
  const HDC memory = CreateCompatibleDC(screen);
  BITMAPINFO info{};
  info.bmiHeader = {sizeof(BITMAPINFOHEADER), width, -height, 1, 32, BI_RGB, 0, 0, 0, 0, 0};
  void *bits = nullptr;
  const HBITMAP bitmap = memory ? CreateDIBSection(screen, &info, DIB_RGB_COLORS, &bits, nullptr, 0) : nullptr;
  if (bitmap && bits) {
    const HGDIOBJ previous = SelectObject(memory, bitmap);
    if (BitBlt(memory, 0, 0, width, height, screen, around.left, around.top, SRCCOPY)) {
      GdiFlush();
      const auto *pixel = static_cast<const std::uint8_t *>(bits);
      std::vector<int> shades;
      for (int i = 0; i < width * height; i += 3)
        shades.push_back((pixel[i * 4] * 114 + pixel[i * 4 + 1] * 587 + pixel[i * 4 + 2] * 299) / 1000);
      std::nth_element(shades.begin(), shades.begin() + static_cast<std::ptrdiff_t>(shades.size() / 2), shades.end());
      light = shades[shades.size() / 2] < 128; // 背景深，浮窗就浅
    }
    SelectObject(memory, previous);
  }
  if (bitmap)
    DeleteObject(bitmap);
  if (memory)
    DeleteDC(memory);
  ReleaseDC(nullptr, screen);
  return light;
}

std::vector<TranslateFloat::Button> TranslateFloat::buttons() const {
  const wchar_t *fill = phase_ == Phase::Failed ? L"重试 Enter" : phase_ == Phase::NeedsSetup ? L"去设置" : committing_ ? L"译好就填" : L"填译文 Enter";
  return {{fill, Action::Fill}, {L"填原文 Shift+Enter", Action::Original}, {L"取消 Esc", Action::Cancel}};
}

TranslateFloat::Action TranslateFloat::hit(LPARAM point) const {
  RECT client{};
  const auto size = device_.GetClientSize();
  if (!GetClientRect(window_, &client) || client.right <= 0 || client.bottom <= 0)
    return Action::None;
  // 按画图时的同一个比例换算，和显示器缩放无关。
  const float x = static_cast<float>(static_cast<short>(LOWORD(point))) * size.width / static_cast<float>(client.right);
  const float y = static_cast<float>(static_cast<short>(HIWORD(point))) * size.height / static_cast<float>(client.bottom);
  if (y >= row_) {
    for (const auto &b : drawn_)
      if (x >= b.box.left - 3 && x < b.box.right + 3)
        return b.action;
    return Action::None;
  }
  return y < split_ ? Action::Original : Action::Fill;
}

void TranslateFloat::hover(Action action) {
  if (hover_ == action)
    return;
  hover_ = action;
  InvalidateRect(window_, nullptr, FALSE);
}

void TranslateFloat::perform(Action action) {
  if (!lease_ || draft_.text.empty())
    return;
  tries_ = 0;
  switch (action) {
  case Action::None:
    return;
  case Action::Original:
    pending_ = draft_.text;
    break;
  case Action::Cancel:
    pending_.assign(1, draft_cancelled);
    break;
  case Action::Fill:
    if (phase_ == Phase::NeedsSetup) {
      callbacks_.open_settings();
    } else if (phase_ == Phase::Ready) {
      pending_ = translation_;
    } else if (phase_ == Phase::Failed) {
      begin();
      show();
    } else {
      // 还没译好：和按 Enter 一样，译好就填。
      committing_ = true;
      if (phase_ == Phase::Waiting)
        begin();
      show();
    }
    break;
  }
  clicked_ = !pending_.empty();
  if (clicked_)
    shield(window_);
  deliver();
}

namespace {
constexpr float kMaxText = 520, kMinText = 220, kPadX = 14, kPadY = 9, kGap = 4, kButtonX = 8, kButtonY = 3, kButtonGap = 6;
struct Lines {
  Microsoft::WRL::ComPtr<IDWriteTextLayout> source, target;
  std::vector<Microsoft::WRL::ComPtr<IDWriteTextLayout>> labels;
  std::vector<D2D1_RECT_F> boxes; // 相对按钮那排的左上角
  float width = 0, source_height = 0, target_height = 0, row_height = 0;
  float height() const { return kPadY * 2 + source_height + target_height + row_height + kGap * 3; }
};
Lines measure(msimeui::DeviceResources &device, const std::wstring &source, const std::wstring &target, const std::vector<std::wstring> &labels) {
  Lines out;
  const auto line = [&](const std::wstring &text, float size, DWRITE_FONT_WEIGHT weight, float &width, float &height) {
    Microsoft::WRL::ComPtr<IDWriteTextLayout> layout;
    auto *format = device.GetTextFormat(kFont, size, weight, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_WORD_WRAPPING_WRAP);
    DWRITE_TEXT_METRICS m{};
    if (!format || FAILED(device.GetDWriteFactory()->CreateTextLayout(text.c_str(), static_cast<UINT32>(text.size()), format, kMaxText, 4096.0f, layout.GetAddressOf())) ||
        FAILED(layout->GetMetrics(&m)))
      throw std::runtime_error("Translate float text unavailable");
    width = std::ceil(m.width) + 1;
    height = std::ceil(m.height);
    return layout;
  };
  float source_width = 0, target_width = 0, x = 0;
  out.source = line(source, 13, DWRITE_FONT_WEIGHT_NORMAL, source_width, out.source_height);
  out.target = line(target, 17, DWRITE_FONT_WEIGHT_NORMAL, target_width, out.target_height);
  for (const auto &label : labels) {
    float width = 0, height = 0;
    out.labels.push_back(line(label, 11, DWRITE_FONT_WEIGHT_NORMAL, width, height));
    out.boxes.push_back({x, 0, x + width + kButtonX * 2, height + kButtonY * 2});
    out.row_height = (std::max)(out.row_height, height + kButtonY * 2);
    x = out.boxes.back().right + kButtonGap;
  }
  out.width = (std::max)({source_width, target_width, x - kButtonGap});
  out.width = std::clamp(out.width, kMinText, kMaxText);
  return out;
}
template <class Buttons> std::vector<std::wstring> labels_of(const Buttons &buttons) {
  std::vector<std::wstring> out;
  for (const auto &b : buttons)
    out.push_back(b.label);
  return out;
}
} // namespace

void TranslateFloat::show() {
  if (failed_ || !window_ || !lease_ || draft_.text.empty())
    return;
  const auto candidates = window_box(FindWindowW(kCandidateClass, nullptr));
  // 刚选完字，候选窗马上就关：等它关了直接出现在光标下面，不先在它下面闪一下。
  if (const auto now = GetTickCount64(); !IsWindowVisible(window_) && candidates) {
    if (!waiting_since_)
      waiting_since_ = now;
    if (now - waiting_since_ < 200)
      return;
  }
  waiting_since_ = 0;
  DpiScope dpi;
  if (!device_.EnsureFactories())
    throw std::runtime_error("Translate float factories unavailable");
  const POINT caret{draft_.x, draft_.y};
  const HMONITOR monitor = MonitorFromPoint(caret, MONITOR_DEFAULTTONEAREST);
  MONITORINFO info{};
  info.cbSize = sizeof(info);
  if (!GetMonitorInfoW(monitor, &info))
    return;
  if (MonitorFromWindow(window_, MONITOR_DEFAULTTONULL) != monitor) {
    hide();
    SetWindowPos(window_, nullptr, info.rcWork.left, info.rcWork.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
  }
  const double unit = msime::windows::compat::window_dpi(window_) / 96.0;
  const auto px = [unit](double v) { return static_cast<long>(std::ceil(v * unit)); };
  const std::wstring target = !message_.empty() ? message_ : !translation_.empty() ? translation_ : L"…";
  const auto lines = measure(device_, draft_.text, target, labels_of(buttons()));
  const long line = px(22);
  const std::optional<Box> current = placed_ ? window_box(window_) : std::nullopt;
  const Box box = place_float(caret.x, caret.y, line, px(lines.width + kPadX * 2), px(lines.height()), px(6),
                              {info.rcWork.left, info.rcWork.top, info.rcWork.right, info.rcWork.bottom},
                              candidates, current);
  if (!sampled_.x && !sampled_.y) {
    light_ = sample_background(caret, line);
    sampled_ = caret;
    if (!sampled_.x && !sampled_.y)
      sampled_.x = 1;
  }
  const bool same = current && current->left == box.left && current->top == box.top && current->right == box.right && current->bottom == box.bottom;
  if (!same && !SetWindowPos(window_, HWND_TOPMOST, box.left, box.top, box.right - box.left, box.bottom - box.top, SWP_NOACTIVATE | SWP_SHOWWINDOW))
    throw std::runtime_error("Translate float positioning failed");
  placed_ = true;
  InvalidateRect(window_, nullptr, FALSE);
}

void TranslateFloat::paint() {
  PAINTSTRUCT state{};
  if (!BeginPaint(window_, &state))
    return;
  struct End {
    HWND window;
    PAINTSTRUCT &state;
    ~End() { EndPaint(window, &state); }
  } end{window_, state};
  if (!device_.EnsureForComposition(window_))
    throw std::runtime_error("Translate float device unavailable");
  auto *target = device_.GetRenderTarget();
  if (!target)
    throw std::runtime_error("Translate float target unavailable");
  const auto brush = [&](unsigned rgb, float alpha = 1.0f) {
    auto *b = device_.GetSolidColorBrush(D2D1::ColorF(rgb, alpha));
    if (!b)
      throw std::runtime_error("Translate float brush unavailable");
    return b;
  };
  const std::wstring shown = !message_.empty() ? message_ : !translation_.empty() ? translation_ : L"…";
  auto items = buttons();
  const auto lines = measure(device_, draft_.text, shown, labels_of(items));
  const auto size = device_.GetClientSize();
  const unsigned ink = light_ ? 0x1D1D1F : 0xF5F5F7, soft = light_ ? 0x5F5F66 : 0xB0B0B6;
  target->BeginDraw();
  target->Clear(D2D1::ColorF(0, 0.0f));
  const D2D1_ROUNDED_RECT card{{0.5f, 0.5f, size.width - 0.5f, size.height - 0.5f}, 8, 8};
  target->FillRoundedRectangle(card, brush(light_ ? 0xFFFFFF : 0x242426));
  target->DrawRoundedRectangle(card, brush(light_ ? 0x000000 : 0xFFFFFF, 0.18f), 1.0f);
  // 鼠标指着哪一个，就把会填进去的那一行也垫上颜色。
  const auto back = [&](float top, float bottom) {
    target->FillRoundedRectangle({{kPadX - 7, top - 1, size.width - kPadX + 7, bottom + 1}, 5, 5}, brush(light_ ? 0x000000 : 0xFFFFFF, 0.09f));
  };
  float y = kPadY;
  if (hover_ == Action::Original)
    back(y, y + lines.source_height);
  target->DrawTextLayout({kPadX, y}, lines.source.Get(), brush(soft));
  y += lines.source_height + kGap;
  split_ = y - kGap / 2;
  const bool error = phase_ == Phase::Failed || phase_ == Phase::NeedsSetup;
  if (hover_ == Action::Fill)
    back(y, y + lines.target_height);
  // 还在等新译文时，上一句的译文淡着显示。
  const bool stale = phase_ == Phase::Waiting || (phase_ == Phase::Working && translation_.empty());
  target->DrawTextLayout({kPadX, y}, lines.target.Get(), error ? brush(light_ ? 0xB3261E : 0xFF9F97) : brush(ink, stale ? 0.45f : 1.0f));
  y += lines.target_height + kGap * 2;
  row_ = y - kGap;
  for (std::size_t i = 0; i < items.size(); ++i) {
    auto &box = items[i].box;
    box = {kPadX + lines.boxes[i].left, y, kPadX + lines.boxes[i].right, y + lines.boxes[i].bottom};
    const bool on = hover_ == items[i].action;
    target->FillRoundedRectangle({box, 5, 5}, brush(light_ ? 0x000000 : 0xFFFFFF, on ? 0.18f : 0.07f));
    target->DrawTextLayout({box.left + kButtonX, y + kButtonY}, lines.labels[i].Get(), brush(on ? ink : soft));
  }
  drawn_ = std::move(items);
  const HRESULT drawn = target->EndDraw();
  const HRESULT presented = SUCCEEDED(drawn) ? device_.Present() : drawn;
  if (msimeui::DeviceResources::IsDeviceLost(presented)) {
    device_.DiscardTarget();
    InvalidateRect(window_, nullptr, FALSE);
    return;
  }
  if (FAILED(presented))
    throw std::runtime_error("Translate float drawing failed");
}

LRESULT CALLBACK TranslateFloat::procedure(HWND window, UINT message, WPARAM w, LPARAM l) noexcept {
  auto *self = reinterpret_cast<TranslateFloat *>(GetWindowLongPtrW(window, GWLP_USERDATA));
  if (message == WM_NCCREATE) {
    self = static_cast<TranslateFloat *>(reinterpret_cast<CREATESTRUCTW *>(l)->lpCreateParams);
    self->window_ = window;
    SetWindowLongPtrW(window, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
  }
  if (!self || self->failed_)
    return DefWindowProcW(window, message, w, l);
  try {
    switch (message) {
    case WM_HOTKEY:
    case kToggle:
      self->toggle();
      return self->enabled_ ? 2 : 1;
    case kReload:
      return self->reload_settings();
    case kWake:
      self->tick();
      return 0;
    case WM_MOUSEACTIVATE:
      return MA_NOACTIVATE;
    case WM_MOUSEMOVE: {
      TRACKMOUSEEVENT leave{sizeof(leave), TME_LEAVE, window, 0};
      TrackMouseEvent(&leave);
      self->hover(self->hit(l));
      return 0;
    }
    case WM_MOUSELEAVE:
      self->hover(Action::None);
      return 0;
    // 按下时指着哪个就算哪个：松开前译文刚好到了、浮窗变了大小，也不会变成另一个。
    case WM_LBUTTONDOWN:
      self->pressed_ = self->hit(l);
      return 0;
    case WM_LBUTTONUP:
      self->perform(std::exchange(self->pressed_, Action::None));
      return 0;
    case kHit:
      return static_cast<LRESULT>(self->hit(l));
    case WM_ERASEBKGND:
      return 1;
    case WM_DISPLAYCHANGE:
    case WM_DWMCOMPOSITIONCHANGED:
    case WM_DPICHANGED:
      self->device_.DiscardTarget();
      InvalidateRect(window, nullptr, FALSE);
      return 0;
    case WM_PAINT:
      self->paint();
      return 0;
    }
  } catch (...) {
    self->fail();
    return 0;
  }
  return DefWindowProcW(window, message, w, l);
}
} // namespace koyun
