// LocalAsr.h 的 C 接口。异常不能越过这里进入 Rust。
#include "LocalAsr.h"

#include <chrono>
#include <cstring>
#include <exception>
#include <sstream>

using namespace msime::voice;
using TextCallback = void (*)(void *, const char *);

namespace {
template <class F> int guarded(TextCallback on_error, void *context, F &&body) {
  try {
    body();
    return 1;
  } catch (const std::exception &error) {
    on_error(context, error.what());
  } catch (...) {
    on_error(context, "unknown");
  }
  return 0;
}
} // namespace

extern "C" {
int koyun_asr_available() { return sherpa_runtime_available() ? 1 : 0; }

void *koyun_asr_open(const char *model_dir, const char *hotwords, TextCallback on_partial,
                     TextCallback on_error, void *context) {
  LocalAsrSession *session = nullptr;
  guarded(on_error, context, [&] {
    LocalAsrOptions options;
    options.model_dir = model_dir;
    options.language = "auto";
    std::istringstream words(hotwords);
    for (std::string word; std::getline(words, word);)
      if (!word.empty())
        options.hotwords.push_back(word);
    session = new LocalAsrSession(
        options, [=](const std::string &text) { on_partial(context, text.c_str()); });
  });
  return session;
}

int koyun_asr_accept(void *session, const float *samples, std::size_t count, TextCallback on_error,
                     void *context) {
  return guarded(on_error, context,
                 [&] { static_cast<LocalAsrSession *>(session)->accept(samples, count); });
}

int koyun_asr_finish(void *session, TextCallback on_text, TextCallback on_error, void *context) {
  return guarded(on_error, context, [&] {
    on_text(context, static_cast<LocalAsrSession *>(session)->finish().c_str());
  });
}

void koyun_asr_free(void *session) { delete static_cast<LocalAsrSession *>(session); }

void koyun_asr_release_idle(unsigned seconds) {
  release_idle_local_models(std::chrono::seconds(seconds));
}
}
