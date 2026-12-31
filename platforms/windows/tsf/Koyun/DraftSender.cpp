#include "DraftSender.h"

#include "Ipc.h"

#include <algorithm>
#include <deque>
#include <windows.h>

namespace
{
SRWLOCK g_lock = SRWLOCK_INIT;
std::deque<koyun::DraftMessage> g_pending;
bool g_flushing = false;

void CALLBACK Flush(PTP_CALLBACK_INSTANCE instance, void *context)
{
    FreeLibraryWhenCallbackReturns(instance, static_cast<HMODULE>(context));
    for (;;)
    {
        AcquireSRWLockExclusive(&g_lock);
        if (g_pending.empty())
        {
            g_flushing = false;
            ReleaseSRWLockExclusive(&g_lock);
            return;
        }
        const koyun::DraftMessage next = std::move(g_pending.front());
        g_pending.pop_front();
        ReleaseSRWLockExclusive(&g_lock);
        (void)SendToAuxNamedpipe(koyun::encode_draft(next));
    }
}
} // namespace

void QueueKoyunDraft(koyun::DraftMessage message)
{
    if (message.client == 0 || message.focus == 0)
    {
        return;
    }
    AcquireSRWLockExclusive(&g_lock);
    g_pending.erase(std::remove_if(g_pending.begin(), g_pending.end(),
                                   [&](const koyun::DraftMessage &old) { return old.client == message.client; }),
                    g_pending.end());
    g_pending.push_back(std::move(message));
    if (!g_flushing)
    {
        // 拿一个加载器引用，回调运行时 DLL 不会被卸载。
        HMODULE module = nullptr;
        if (GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, reinterpret_cast<LPCWSTR>(&Flush), &module))
        {
            g_flushing = true;
            if (!TrySubmitThreadpoolCallback(Flush, module, nullptr))
            {
                g_flushing = false;
                FreeLibrary(module);
            }
        }
    }
    ReleaseSRWLockExclusive(&g_lock);
}
