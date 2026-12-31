#pragma once
#include "../../common/KoyunDraft.h"
// 把草稿交给 Server。写管道在线程池上做，按键线程不等；同一线程的草稿只留最新的一份。
void QueueKoyunDraft(koyun::DraftMessage message);
