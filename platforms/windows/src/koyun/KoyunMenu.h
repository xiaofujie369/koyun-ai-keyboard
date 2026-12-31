#pragma once
#include "FloatingToolbarSettings.h"
#include "TrayMenuLayout.h"
#include <string>
#include <utility>
#include <vector>

namespace koyun {
// 状态栏只留每天用得到的：中/英、译、标点、设置。
inline msime::windows::FloatingToolbarSettings toolbar_settings(msime::windows::FloatingToolbarSettings value, bool translate) {
  value.items = {false, true, false, false, false, true};
  value.language = true;
  value.translate = translate;
  value.input_scheme = value.handwriting = value.voice = value.show_logo = false;
  return value;
}

// 托盘菜单和状态栏右键菜单。别的选项都在设置窗口里。
inline std::vector<msime::windows::TrayMenuItem> menu_items(const std::string &product, const msime::windows::TrayMenuState &state,
                                                            const std::string &hotkey, bool translate) {
  using msime::windows::TrayMenuCommand;
  using msime::windows::TrayMenuItem;
  using msime::windows::TrayMenuRowKind;
  std::vector<TrayMenuItem> items;
  const auto rule = [&](TrayMenuRowKind kind, std::string label) {
    TrayMenuItem item;
    item.kind = kind;
    item.label = std::move(label);
    item.available = false;
    items.push_back(std::move(item));
  };
  const auto row = [&](TrayMenuCommand command, std::string label, bool available, bool checked, std::string hint = {}) {
    TrayMenuItem item;
    item.command = command;
    item.label = std::move(label);
    item.hint = std::move(hint);
    item.available = available;
    item.checked = checked;
    items.push_back(std::move(item));
  };
  rule(TrayMenuRowKind::Header, product);
  rule(TrayMenuRowKind::Separator, {});
  row(TrayMenuCommand::ToggleKoyunTranslate, "打字翻译", translate, state.koyun_translate, hotkey);
  rule(TrayMenuRowKind::Separator, {});
  const bool known = state.chinese.has_value(), english = known && (!*state.chinese || state.dedicated_english);
  row(TrayMenuCommand::SelectChinese, "中文", known, known && !english, state.language_hint);
  row(TrayMenuCommand::SelectEnglish, "英文", known, english);
  row(TrayMenuCommand::ToggleChinesePunctuation, "中文标点", state.chinese_punctuation.has_value() && !state.punctuation_locked,
      state.chinese_punctuation.value_or(false), msime::windows::tray_menu_punctuation_hint);
  row(TrayMenuCommand::ToggleTraditionalOutput, "繁体字", true, state.traditional_output);
  rule(TrayMenuRowKind::Separator, {});
  row(TrayMenuCommand::ToggleFloatingToolbar, "显示状态栏", true, state.floating_toolbar);
  row(TrayMenuCommand::OpenSettings, "设置…", true, false);
  return items;
}
} // namespace koyun
