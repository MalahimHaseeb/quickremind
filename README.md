# QuickRemind

Press a shortcut. Say what to remember. Get reminded out loud, right on time.

# Demo

https://github.com/user-attachments/assets/fd585293-0957-4cab-a822-f19139b7be09

## Why I built this

I forget things. A lot. In the middle of work I would remember something small, like sending a file or calling someone, and by the time I opened a reminder app the thought was gone. Opening an app, picking a date and typing a note is too many steps for a thought that lasts three seconds.

So I built QuickRemind. It sits quietly in the background. One shortcut opens it, I say what I need to remember and when, and it speaks the reminder at exactly that time.

# Where to Download

https://github.com/user-attachments/assets/de3acd5d-b1f4-429d-9fa9-2b98b2828901

## Download

Go to the latest release and download the file for your computer:

https://github.com/MalahimHaseeb/quickremind/releases/latest

**Windows:** download the .msi or .exe file and run it.

**Mac:** download the .dmg file and drag the app in. The first time, right click the app and choose Open.

**Linux (Ubuntu and Debian):** download the .deb file, open a terminal in the folder where it downloaded, and run:

```
sudo apt install ./QuickRemind*.deb
```

Your computer may say the app is from an unknown publisher or potentially unsafe. That is normal for a new free app that is not in a store yet. On Ubuntu, installing with the command above avoids the warning screen.

## First time you open it

QuickRemind downloads its voice model once. It is about 42 MB, so you need internet for that one time. You can type reminders while it downloads. After that, voice works without internet.

## How to use it

1. Press **Ctrl + Shift + Space** from anywhere. If that does not work on your computer, **Ctrl + Alt + R** also opens it, or click the QuickRemind icon in the top bar and choose Add reminder.
2. Click the microphone button and say what and when (for example: "Remind me tomorrow at 8 am to take my charger"). Your words appear in the box as you speak.
3. Pause for a moment when you finish speaking (or press **Enter** / click the microphone button). It stops automatically, shows what it understood, and lets you press **Enter** or **Save** to add it, **Edit** to change it, or **Esc** to cancel.
4. At the time you chose, it speaks the reminder out loud.

You can also type instead of speaking.

Things you can say:

- Remind me in 20 minutes to stretch
- Remind me today at 12.40 pm to log in to LinkedIn
- Remind me on 30 November at 11 am to call the bank
- Remind me on Friday at 6 pm to pay the bill

## Your reminders list

Reminders are grouped by date. Each date has its own heading at the top, and every reminder for that day sits right under it, in time order. Today is highlighted in green, and the newest dates are at the top.

Reminders do not disappear after they are spoken. They stay in the list so you can see what you had for the day.

Each reminder has:

- **A round check button** on the left. Click it when you have done the thing and the reminder gets a line through it. If the time has not come yet, it will not speak at all. Click it again to undo and it becomes active again, as long as its time is still ahead.
- **An edit icon** to change the text, date or time. Moving it to a new time makes it active again.
- **A delete icon** to remove just that one reminder.

Each date also has a **Clear** button next to its heading. It deletes every reminder on that date in one go. **Clear All** at the top of the list deletes everything.

For example, say you set "call the bank" for 11 am and "pay the bill" for 6 pm on the same day. Both sit under that date. At 11 am it speaks the first one, you call the bank, and you click the circle so it gets crossed out. The bill stays open until you do it. At the end of the week you press Clear on that date and the whole day is gone.

If your computer was off when a reminder was due, QuickRemind tells you about it the next time you open the computer. It plays them one at a time, never all at once, and they stay in your list afterwards.

## Linux: shortcut not working?

On Ubuntu's default desktop, apps are not allowed to listen for shortcut keys. If Ctrl + Shift + Space does nothing, run this once in a terminal and the shortcut will start working:

```
python3 - <<'EOF'
import ast
import subprocess

schema = "org.gnome.settings-daemon.plugins.media-keys"
path = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/quickremind/"
binary = [l for l in subprocess.check_output(["dpkg", "-L", "quick-remind"]).decode().split() if l.startswith("/usr/bin/")][0]
current = subprocess.check_output(["gsettings", "get", schema, "custom-keybindings"]).decode().strip()
if current.startswith("@as"):
    current = "[]"
items = ast.literal_eval(current)
if path not in items:
    items.append(path)
subprocess.check_call(["gsettings", "set", schema, "custom-keybindings", str(items)])
key = schema + ".custom-keybinding:" + path
subprocess.check_call(["gsettings", "set", key, "name", "QuickRemind"])
subprocess.check_call(["gsettings", "set", key, "command", binary])
subprocess.check_call(["gsettings", "set", key, "binding", "<Control><Shift>space"])
EOF
```

If the popup opens but you cannot type right away, click inside it once.

## Made by

Malahim Haseeb
