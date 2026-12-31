#pragma once
#include "KoyunDraft.h"
#include "SessionController.h"
#include <atomic>
#include <condition_variable>
#include <functional>
#include <mutex>
#include <optional>
#include <string>
#include <thread>
#include <vector>
// 先包含 windows.h：它的 DrawText 宏要在 Direct2D 的声明之前生效。
#include <windows.h>
#include <msimeui/DeviceResources.h>

namespace koyun {
// 译文浮窗：贴着正在打的字，上面一行中文，下面一行译文，按 Enter 填译文。颜色和聊天窗口相反，看得清。
// 除了 receive，都只在 Server 界面线程用。
class TranslateFloat final {
public:
  using FocusLease = msime::windows::FocusLease;
  struct Callbacks {
    std::function<std::optional<FocusLease>()> focus;
    std::function<bool(const FocusLease &)> focus_current;
    // 光标处现在用的是不是这个输入法。
    std::function<bool()> active;
    // 把文字和草稿版本号交给 TIP 填进应用。
    std::function<msime::windows::VoiceCompositionResult(const FocusLease &, std::wstring_view, wchar_t)> deliver;
    std::function<void()> open_settings;
    // 开关、快捷键或停用的程序变了，要重新告诉每个应用。
    std::function<void()> mode_changed;
    // 诊断日志：只有编号、长度和状态，不写文字。
    std::function<void(const std::string &)> log;
  };
  explicit TranslateFloat(Callbacks callbacks);
  ~TranslateFloat();
  TranslateFloat(const TranslateFloat &) = delete;
  TranslateFloat &operator=(const TranslateFloat &) = delete;
  bool enabled() const { return enabled_; }
  // 开关的快捷键，写给人看；没设或被占用时为空。
  std::string hotkey_text() const;
  void set_enabled(bool on);
  void toggle();
  // 用户在应用规则里停用了这个进程。
  static bool app_disabled(std::uint32_t pid);
  // Aux 线程交来的草稿，任意线程。
  void receive(DraftMessage message);
  // 界面线程每轮循环调一次。
  void tick() noexcept;
  // 刚切换过：取走一次提示，显示在光标旁。
  struct Notice {
    std::wstring text, announcement;
  };
  std::optional<Notice> take_notice();

private:
  enum class Phase { Idle, Waiting, Working, Ready, Failed, NeedsSetup };
  struct Update {
    unsigned job = 0;
    int kind = 0;
    std::wstring text;
  };
  static LRESULT CALLBACK procedure(HWND, UINT, WPARAM, LPARAM) noexcept;
  static void sink(void *context, int kind, const char16_t *text, std::size_t length);
  void work();
  void apply(DraftMessage message, const FocusLease &lease);
  void step();
  void note(const char *what, const DraftMessage &message) const;
  void fail();
  void drain_updates();
  void begin();
  void cancel_job();
  void deliver();
  void reset();
  void show();
  void hide();
  void paint();
  bool sample_background(POINT caret, long line);
  // 用鼠标能做的事，和按键一一对应：Enter、Shift+Enter、Esc。
  enum class Action { None, Fill, Original, Cancel };
  struct Button {
    std::wstring label;
    Action action;
    D2D1_RECT_F box{};
  };
  std::vector<Button> buttons() const;
  Action hit(LPARAM point) const;
  void hover(Action action);
  void perform(Action action);
  msimeui::DeviceResources device_;
  Callbacks callbacks_;
  HWND window_ = nullptr;
  bool enabled_ = false;
  bool failed_ = false;
  std::optional<Notice> notice_;
  bool hotkey_ = false;
  LRESULT reload_settings();

  std::optional<FocusLease> lease_;
  std::uint64_t lost_at_ = 0;
  DraftMessage draft_;
  std::wstring exe_;
  Phase phase_ = Phase::Idle;
  std::wstring translation_, message_, language_;
  // 用户按了 Enter，等译文。pending_ 是正要填的文字，管道忙就下一轮再试；sent_ 是已经交出去、等 TIP 回话的。
  bool committing_ = false;
  std::wstring pending_, sent_;
  // 应用偶尔不收（例如网页刚刷新）：没有回话就再送。TIP 填过以后草稿就空了，重送不会填两遍。
  std::uint64_t sent_at_ = 0;
  int tries_ = 0;
  // pending_ 是用户用鼠标点的，不是等来的译文。
  bool clicked_ = false;
  std::optional<Box> candidates_;
  std::uint64_t due_at_ = 0;
  bool light_ = true;
  bool placed_ = false;
  // 首次显示在等候选窗关闭的起点；候选窗关掉后回到光标下面的时刻。0 表示没有。
  unsigned long long waiting_since_ = 0, settle_at_ = 0;
  // 上次画出来的分界，点击按它判断：原文那行的底、按钮那排的顶（DIP）。
  float split_ = 0, row_ = 0;
  std::vector<Button> drawn_;
  Action hover_ = Action::None, pressed_ = Action::None;
  POINT sampled_{};

  std::mutex mutex_;
  std::condition_variable wake_;
  std::vector<std::pair<DraftMessage, std::uint64_t>> inbox_;
  std::vector<Update> updates_;
  struct Work {
    unsigned job = 0;
    std::wstring exe, text;
    // 非空时不翻译，只记一条历史。
    std::wstring remember;
  };
  std::vector<Work> queue_;
  bool stopping_ = false;
  // 正在跑的一份翻译和它的取消标志。
  std::atomic<long> cancel_{0};
  std::atomic<unsigned> job_{0};
  std::thread worker_;
};
} // namespace koyun
