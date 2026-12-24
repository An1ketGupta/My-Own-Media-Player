"""Keep the display on while the importing script runs. Nothing is saved; it ends with the process."""
import ctypes
ctypes.windll.kernel32.SetThreadExecutionState(0x80000000|0x2|0x1)
ctypes.windll.user32.mouse_event(1,1,0,0,0); ctypes.windll.user32.mouse_event(1,-1,0,0,0)
