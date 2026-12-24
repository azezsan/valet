# Keeping a Windows PC awake

What the app asks of Windows so that the PC does not go to sleep, or turn its screen off, at the wrong time. The rules are in `recorder_core::awake` and, for a recording, `recorder_core::built_in`; the calls are in `recorder_core::platform`.

**Source**: [SetThreadExecutionState](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-setthreadexecutionstate), read 2026-12-24.

- Windows counts the mouse, the keyboard and a change of the window in front as use. **A busy disk or processor and a moving picture are not use**, so an export, an upload or a watched video has to say so.
- With `ES_CONTINUOUS` a wish lasts until the same thread takes it back or ends. It is held for each thread by itself, so the work's own thread makes it and takes it back.
- Without `ES_CONTINUOUS` the call only begins the idle time again and leaves nothing behind.
- It stops the PC's own going to sleep, not a person who presses the power button, and not a screen saver.
- An open sound stream keeps the PC awake too, playing or not (`docs/apis/libobs.md`, `docs/apis/ffmpeg.md`).

| While                                                                            | The PC sleeps | The screen goes off | How                                                  |
| -------------------------------------------------------------------------------- | ------------- | ------------------- | ---------------------------------------------------- |
| something is recorded                                                            | no            | no                  | `ES_CONTINUOUS`, taken back at the end               |
| an export, a copy, a post, a download from a cloud or a phone's download is made | no            | yes                 | `ES_CONTINUOUS`, taken back at the end               |
| a video plays in the player or the editor                                        | no            | no                  | the idle time begun again every 30 s, as it is drawn |
| nothing                                                                          | yes           | yes                 |                                                      |

`powercfg /requests`, as an administrator, shows who keeps a PC awake. The wish that does not last is not in it.
