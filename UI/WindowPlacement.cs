using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Forms;
using System.Windows.Interop;
using Kilasify.Storage;

namespace Kilasify.UI;

internal sealed partial class WindowPlacement(Window window)
{
    private const uint KeepSizeAndOrder = 0x0001 | 0x0004 | 0x0010;
    private nint Handle => new WindowInteropHelper(window).Handle;

    public WidgetPosition ReadPosition()
    {
        GetWindowRect(Handle, out var rect);
        return new WidgetPosition(rect.Left, rect.Top);
    }

    public void Restore(WidgetPosition? saved)
    {
        if (saved is not null)
        {
            var screen = Array.Find(Screen.AllScreens, candidate => candidate.WorkingArea.Contains(saved.Left + 12, saved.Top + 12));
            if (screen is not null)
            {
                MoveWithin(screen.WorkingArea, saved.Left, saved.Top);
                return;
            }
        }

        var area = (Screen.PrimaryScreen ?? Screen.FromHandle(Handle)).WorkingArea;
        if (GetWindowRect(Handle, out var rect))
            MoveWithin(area, area.Left + (area.Width - rect.Width) / 2, area.Top + 10);
    }

    public void KeepVisible()
    {
        var position = ReadPosition();
        MoveWithin(Screen.FromHandle(Handle).WorkingArea, position.Left, position.Top);
    }

    private void MoveWithin(Rectangle area, int left, int top)
    {
        if (!GetWindowRect(Handle, out var rect))
            return;

        left = Math.Clamp(left, area.Left, Math.Max(area.Left, area.Right - rect.Width));
        top = Math.Clamp(top, area.Top, Math.Max(area.Top, area.Bottom - rect.Height));
        if (left != rect.Left || top != rect.Top)
            SetWindowPos(Handle, 0, left, top, 0, 0, KeepSizeAndOrder);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeRect
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
        public readonly int Width => Right - Left;
        public readonly int Height => Bottom - Top;
    }

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetWindowRect(nint window, out NativeRect rect);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetWindowPos(nint window, nint insertAfter, int x, int y, int width, int height, uint flags);
}
