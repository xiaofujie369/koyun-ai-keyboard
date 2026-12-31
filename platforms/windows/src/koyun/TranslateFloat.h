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
    // 把文字和草稿版本号交给 TIP 填进应用。
    std::function<msime::windows::VoiceCompositionResult(const FocusLease &, std::wstring_view, wchar_t)> deliver;
    std::function<void()> open_settings;
    std::function<void()> mode_changed;
    // 诊断日志：只有编号、长度和状态，不写文字。
    std::function<void(const std::string &)> log;
  };
  explicit TranslateFloat(Callbacks callbacks);
  ~TranslateFloat();
  TranslateFloat(const TranslateFloat &) = delete;
  TranslateFloat &operator=(const TranslateFloat &) = delete;
  bool enabled() const { return enabled_; }
  void set_enabled(bool on);
  void toggle() { set_enabled(!enabled_); }
  // Aux 线程交来的草稿，任意线程。
  void receive(DraftMessage message);
  // 界面线程每轮循环调一次。
  void tick() noexcept;
  // 刚被快捷键切换过：取走一次，用来在光标旁提示。
  std::optional<bool> take_toggled();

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
  void deliver(const std::wstring &text);
  void reset();
  void show();
  void hide();
  void paint();
  bool sample_background(POINT caret, long line);
  std::wstring hint() const;
  msimeui::DeviceResources device_;
  Callbacks callbacks_;
  HWND window_ = nullptr;
  bool enabled_ = false;
  bool failed_ = false;
  std::optional<bool> toggled_;

  std::optional<FocusLease> lease_;
  std::uint64_t lost_at_ = 0;
  DraftMessage draft_;
  std::wstring exe_;
  Phase phase_ = Phase::Idle;
  std::wstring translation_, message_, language_;
  // 用户按了 Enter，等译文；填出去以后等 TIP 回话。
  bool committing_ = false;
  std::wstring sent_;
  std::optional<Box> candidates_;
  std::uint64_t due_at_ = 0;
  bool light_ = true;
  bool placed_ = false;
  // 首次显示在等候选窗关闭的起点；候选窗关掉后回到光标下面的时刻。0 表示没有。
  unsigned long long waiting_since_ = 0, settle_at_ = 0;
  float split_ = 0;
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
