// 译文草稿：打开翻译后，中文不写进应用，先攒在这里；按 Enter 由 Server 送回译文再写进去。
#include "Private.h"
#include "Globals.h"
#include "MetasequoiaIME.h"
#include "CompositionProcessorEngine.h"
#include "Ipc.h"
#include "DraftSender.h"
#include "../../common/KoyunDraft.h"
#include <algorithm>

void CMetasequoiaIME::_FollowDraftFocus()
{
    // 浏览器几乎每次编辑都会换一个 ITfDocumentMgr，所以按焦点窗口认草稿属于谁。
    const HWND focus = GetFocus();
    if (focus == nullptr || focus == _draftWindow)
    {
        return;
    }
    constexpr size_t maxParked = 16;
    _parkedDrafts.erase(std::remove_if(_parkedDrafts.begin(), _parkedDrafts.end(),
                                       [](const auto &draft) { return !IsWindow(draft.first); }),
                        _parkedDrafts.end());
    if (!_draftText.empty() && IsWindow(_draftWindow))
    {
        if (_parkedDrafts.size() >= maxParked)
        {
            _parkedDrafts.erase(_parkedDrafts.begin());
        }
        _parkedDrafts.emplace_back(_draftWindow, std::move(_draftText));
    }
    _draftText.clear();
    _draftWindow = focus;
    // 正在路上的译文属于原来那个窗口，换号让它作废。
    _draftRevision = koyun::next_revision(_draftRevision);
    const auto mine = std::find_if(_parkedDrafts.begin(), _parkedDrafts.end(),
                                   [focus](const auto &draft) { return draft.first == focus; });
    if (mine != _parkedDrafts.end())
    {
        _draftText = std::move(mine->second);
        _parkedDrafts.erase(mine);
    }
}

bool CMetasequoiaIME::_DraftHere()
{
    _FollowDraftFocus();
    return !_draftText.empty() && _draftWindow == GetFocus();
}

bool CMetasequoiaIME::_DraftCapturing()
{
    if (_draftBypass)
    {
        return false;
    }
    if (_DraftHere())
    {
        return true;
    }
    // Server 连不上时翻不了，全屏游戏自己画候选时没有地方显示：都按普通输入法打字。
    return Global::KoyunTranslateMode.load(std::memory_order_relaxed) && Global::g_connected &&
           !_serverUnavailableFallbackActive && !Global::IsUiLessMode();
}

WCHAR CMetasequoiaIME::_DraftLastChar()
{
    return _DraftHere() ? _draftText.back() : L'\0';
}

void CMetasequoiaIME::_SendDraft(uint32_t flags, const std::wstring &tail)
{
    _draftRevision = koyun::next_revision(_draftRevision);
    koyun::DraftMessage message;
    message.client = GetNamedpipeClientId();
    message.focus = GetNamedpipeFocusToken();
    message.revision = _draftRevision;
    message.flags = flags;
    message.x = _draftPoint.x;
    message.y = _draftPoint.y;
    message.text = _DraftHere() || !tail.empty() ? _draftText + koyun::clean_draft(tail, _draftText.size()) : L"";
    if (Global::TsfDiagnosticLogEnabled.load(std::memory_order_relaxed))
    {
        QueueTsfDiagnosticLog(L"[msime][koyun-draft] send focus=" + std::to_wstring(message.focus) + L" revision=" +
                              std::to_wstring(message.revision) + L" flags=" + std::to_wstring(flags) + L" units=" +
                              std::to_wstring(message.text.size()));
    }
    _draftShown = !message.text.empty();
    QueueKoyunDraft(std::move(message));
}

void CMetasequoiaIME::_ResendDraft()
{
    if (!_DraftHere())
    {
        // 同一个程序里换了输入框，焦点会话没变，Server 不知道要收起浮窗。
        if (_draftShown && GetFocus() != nullptr)
        {
            _SendDraft(0);
        }
        return;
    }
    // 光标可能已经在别处，要在编辑会话里重新量；顺便处理“写到一半关掉翻译”。
    ITfDocumentMgr *document = nullptr;
    ITfContext *context = nullptr;
    if (_pThreadMgr && SUCCEEDED(_pThreadMgr->GetFocus(&document)) && document)
    {
        if (SUCCEEDED(document->GetTop(&context)) && context)
        {
            _KEYSTROKE_STATE state;
            state.Category = CATEGORY_COMPOSING;
            state.Function = FUNCTION_KOYUN_DRAFT;
            _InvokeKeyHandler(context, 0, 0, 0, state, FANY_IME_UNSOLICITED_REQUEST_ID, L"", 0,
                              _CaptureCompositionEpoch(), _CaptureFocusSessionToken());
            context->Release();
        }
        document->Release();
    }
}

bool CMetasequoiaIME::_DivertToDraft(TfEditCookie ec, _In_ ITfContext *pContext, const WCHAR *text, size_t length)
{
    if (text == nullptr || length == 0 || !_DraftCapturing())
    {
        return false;
    }
    // 拼音占着的位置清空；清不掉就不拦，免得拼音留在应用里、中文又进了草稿。
    if (_pComposition != nullptr && FAILED(_EmptyCompositionText(ec)))
    {
        return false;
    }
    const std::wstring added = koyun::clean_draft(std::wstring_view(text, length), _draftText.size());
    if (added.size() < length)
    {
        MessageBeep(MB_OK);
    }
    _draftText += added;
    _NoteDraftPoint(ec, pContext);
    _SendDraft(0);
    if (!Global::KoyunTranslateMode.load(std::memory_order_relaxed))
    {
        // 拼音打到一半时关掉了翻译：选完字就整句填回应用。
        PostMessage(_msgWndHandle, WM_KoyunResendDraft, 0, 0);
    }
    return true;
}

bool CMetasequoiaIME::_ClaimDraftKey(UINT code, WCHAR wch, UINT modifiers, bool windowsKey, bool chinese, bool empty,
                                     _Out_ _KEYSTROKE_STATE *state, _Inout_ WCHAR *claimedWch)
{
    koyun::DraftKeyState key;
    key.draft_empty = empty;
    key.chinese = chinese;
    key.shift = (modifiers & 0b001u) != 0;
    key.shortcut = (modifiers & 0b110u) != 0 || windowsKey;
    const auto action = koyun::draft_key(code, wch, key);
    if (action == koyun::DraftKey::None)
    {
        return false;
    }
    state->Category = CATEGORY_COMPOSING;
    state->Function = FUNCTION_KOYUN_DRAFT;
    // 处理时按键可能已经松开，Shift 这时就记在字符里：回车是填译文，换行是填原文。
    *claimedWch = action == koyun::DraftKey::Original ? L'\n' : wch;
    if (code == VK_RETURN)
    {
        _draftReturnHeld = true;
    }
    return true;
}

HRESULT CMetasequoiaIME::_HandleDraftKey(TfEditCookie ec, _In_ ITfContext *pContext, UINT code, WCHAR wch)
{
    // 排队时以为组字已经结束、轮到它时还没有：什么也不做，不能把这个键漏给应用。
    if (_IsComposing())
    {
        return S_OK;
    }
    if (code == 0 && wch == 0)
    {
        // _ResendDraft：回到这个窗口，或者翻译刚被关掉。
        if (!_DraftHere())
        {
            return S_OK;
        }
        if (!Global::KoyunTranslateMode.load(std::memory_order_relaxed))
        {
            return _FinishDraft(ec, pContext, _draftText);
        }
        _NoteDraftPoint(ec, pContext);
        _SendDraft(0);
        return S_OK;
    }
    koyun::DraftKeyState key;
    key.draft_empty = !_DraftHere();
    key.shift = wch == L'\n';
    key.chinese =
        _pCompositionProcessorEngine && _pCompositionProcessorEngine->GetIMEMode(_pThreadMgr, _tfClientId) != FALSE;
    const bool reachable = Global::g_connected && !_serverUnavailableFallbackActive;
    switch (koyun::draft_key(code, wch, key))
    {
    case koyun::DraftKey::Append:
        if (!_DivertToDraft(ec, pContext, &wch, 1))
        {
            CStringRange typed;
            typed.Set(&wch, 1);
            return _AddCharAndFinalize(ec, pContext, &typed);
        }
        return S_OK;
    case koyun::DraftKey::Backspace:
        koyun::erase_last_character(_draftText);
        if (_draftText.empty())
        {
            // 按住退格删空草稿后，不接着删应用里的字。
            _backspaceHoldArmed = true;
        }
        _SendDraft(0);
        return S_OK;
    case koyun::DraftKey::Cancel:
        _draftText.clear();
        _SendDraft(0);
        return S_OK;
    case koyun::DraftKey::Commit:
        if (reachable)
        {
            _SendDraft(koyun::draft_commit);
            return S_OK;
        }
        [[fallthrough]]; // 翻译程序不在了：把原文交还给用户，不让它丢掉。
    case koyun::DraftKey::Original:
        return _FinishDraft(ec, pContext, _draftText);
    case koyun::DraftKey::Swallow:
        break;
    case koyun::DraftKey::None:
        // 排队时以为草稿里会有字，轮到时却是空的：打的字照样写进应用，别让它消失；回车和编辑键不放。
        if (key.draft_empty && wch >= 0x20 && wch != 0x7f)
        {
            _draftBypass = true;
            const HRESULT hr = _HandleInsertText(ec, pContext, std::wstring(1, wch));
            _draftBypass = false;
            return hr;
        }
        break;
    }
    return S_OK;
}

HRESULT CMetasequoiaIME::_FinishDraft(TfEditCookie ec, _In_ ITfContext *pContext, const std::wstring &text)
{
    const std::wstring written = text;
    _draftBypass = true;
    const HRESULT hr = _HandleInsertText(ec, pContext, written);
    _draftBypass = false;
    if (FAILED(hr))
    {
        return S_OK; // 没写进去：草稿留着，用户可以再按一次。
    }
    _draftText.clear();
    _smartPunctuationShadowChar = written.empty() ? L'\0' : written.back();
    _smartPunctuationShadowValid = !written.empty();
    _SendDraft(0);
    return S_OK;
}

HRESULT CMetasequoiaIME::_HandleKoyunTranslation(TfEditCookie ec, _In_ ITfContext *pContext, const std::wstring &payload)
{
    // 第一个单元是草稿的版本号：之后又打了字、删了字或换了窗口，这份译文就不是用户看着的那一句了。
    const bool clicked = payload.size() > 2 && payload[1] == koyun::draft_clicked;
    const std::wstring text = payload.size() < 2 ? std::wstring() : payload.substr(clicked ? 2 : 1);
    if (text.empty() || !_DraftHere() || static_cast<uint16_t>(payload.front()) != _draftRevision ||
        (_IsComposing() && !clicked))
    {
        return S_OK;
    }
    if (_IsComposing())
    {
        // 下一个词拼到一半就点了浮窗：和按 Esc 一样丢掉这几个字母，再填浮窗里那一句。
        (void)_HandleCancel(ec, pContext);
        if (_IsComposing() || !_DraftHere())
        {
            return S_OK;
        }
    }
    if (text.size() == 1 && text[0] == koyun::draft_cancelled)
    {
        _draftText.clear();
        _SendDraft(0);
        return S_OK;
    }
    return _FinishDraft(ec, pContext, text);
}
