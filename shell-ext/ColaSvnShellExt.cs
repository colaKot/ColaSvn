using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;

[assembly: ComVisible(false)]
[assembly: AssemblyTitle("ColaSvnShellExt")]
[assembly: AssemblyVersion("1.0.0.0")]

namespace ColaSvnShellExt
{
    internal static class Native
    {
        public const uint MF_BYPOSITION = 0x00000400;
        public const uint MF_POPUP = 0x00000010;
        public const uint MF_STRING = 0x00000000;
        public const uint MF_SEPARATOR = 0x00000800;

        public const uint MIIM_FTYPE = 0x00000100;
        public const uint MIIM_ID = 0x00000010;
        public const uint MIIM_STRING = 0x00000040;
        public const uint MIIM_SUBMENU = 0x00000004;
        public const uint MIIM_BITMAP = 0x00000080;

        public const uint SHGFI_ICON = 0x000000100;
        public const uint SHGFI_SMALLICON = 0x000000001;

        public const int SM_CXSMICON = 49;
        public const int SM_CYSMICON = 50;
        public const uint DI_NORMAL = 0x0003;

        [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
        public static extern bool SHGetPathFromIDListW(IntPtr pidl, StringBuilder pszPath);

        [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
        public static extern IntPtr SHGetFileInfoW(string pszPath, uint dwFileAttributes, ref SHFILEINFO psfi, uint cbFileInfo, uint uFlags);

        [DllImport("user32.dll")]
        public static extern bool DestroyIcon(IntPtr hIcon);

        [DllImport("user32.dll")]
        public static extern bool GetIconInfo(IntPtr hIcon, out ICONINFO piconinfo);

        [DllImport("user32.dll")]
        public static extern int GetSystemMetrics(int nIndex);

        [DllImport("user32.dll")]
        public static extern bool DrawIconEx(IntPtr hdc, int x, int y, IntPtr hIcon, int cx, int cy, uint istepIfAniCur, IntPtr hbrFlickerFreeDraw, uint diFlags);

        [DllImport("user32.dll")]
        public static extern IntPtr CreatePopupMenu();

        [DllImport("user32.dll")]
        public static extern bool DestroyMenu(IntPtr hMenu);

        [DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        public static extern bool InsertMenuItemW(IntPtr hMenu, uint uItem, bool fByPosition, ref MENUITEMINFO mii);

        [DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        public static extern bool InsertMenuW(IntPtr hMenu, uint uPosition, uint uFlags, UIntPtr uIDNewItem, string lpNewItem);

        [DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        public static extern bool SetMenuItemInfoW(IntPtr hMenu, uint uItem, bool fByPosition, ref MENUITEMINFO mii);

        [DllImport("gdi32.dll")]
        public static extern IntPtr CreateCompatibleDC(IntPtr hdc);

        [DllImport("gdi32.dll")]
        public static extern bool DeleteDC(IntPtr hdc);

        [DllImport("gdi32.dll")]
        public static extern IntPtr SelectObject(IntPtr hdc, IntPtr h);

        [DllImport("gdi32.dll")]
        public static extern bool DeleteObject(IntPtr hObject);

        [DllImport("gdi32.dll")]
        public static extern IntPtr CreateDIBSection(IntPtr hdc, ref BITMAPINFO pbmi, uint usage, out IntPtr ppvBits, IntPtr hSection, uint offset);

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        public struct SHFILEINFO
        {
            public IntPtr hIcon;
            public int iIcon;
            public uint dwAttributes;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
            public string szDisplayName;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 80)]
            public string szTypeName;
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct ICONINFO
        {
            public bool fIcon;
            public int xHotspot;
            public int yHotspot;
            public IntPtr hbmMask;
            public IntPtr hbmColor;
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct BITMAPINFOHEADER
        {
            public uint biSize;
            public int biWidth;
            public int biHeight;
            public ushort biPlanes;
            public ushort biBitCount;
            public uint biCompression;
            public uint biSizeImage;
            public int biXPelsPerMeter;
            public int biYPelsPerMeter;
            public uint biClrUsed;
            public uint biClrImportant;
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct BITMAPINFO
        {
            public BITMAPINFOHEADER bmiHeader;
            public uint bmiColors;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        public struct MENUITEMINFO
        {
            public uint cbSize;
            public uint fMask;
            public uint fType;
            public uint fState;
            public uint wID;
            public IntPtr hSubMenu;
            public IntPtr hbmpChecked;
            public IntPtr hbmpUnchecked;
            public IntPtr dwItemData;
            public IntPtr dwTypeData;
            public uint cch;
            public IntPtr hbmpItem;
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct CMINVOKECOMMANDINFOEX
        {
            public int cbSize;
            public uint fMask;
            public IntPtr hwnd;
            public IntPtr lpVerb;
            public IntPtr lpParameters;
            public IntPtr lpDirectory;
            public int nShow;
            public uint dwHotKey;
            public IntPtr hIcon;
            public IntPtr lpTitle;
            public IntPtr lpVerbW;
            public IntPtr lpParametersW;
            public IntPtr lpDirectoryW;
            public IntPtr lpTitleW;
            public int ptInvokeX;
            public int ptInvokeY;
        }
    }

    [ComImport, Guid("000214E8-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IShellExtInit
    {
        [PreserveSig]
        int Initialize(IntPtr pidlFolder, IntPtr lpdobj, IntPtr hKeyProgID);
    }

    [ComImport, Guid("000214e4-0000-0000-c000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IContextMenu
    {
        [PreserveSig]
        int QueryContextMenu(IntPtr hmenu, uint indexMenu, uint idCmdFirst, uint idCmdLast, uint uFlags);
        [PreserveSig]
        int InvokeCommand(IntPtr pici);
        [PreserveSig]
        int GetCommandString(UIntPtr idCmd, uint uType, IntPtr pReserved, IntPtr pszName, uint cchMax);
    }

    [ComVisible(true)]
    [Guid("9C6D1B6E-3F3B-4B8F-9C34-7A5E2E9A71D4")]
    [ClassInterface(ClassInterfaceType.None)]
    public class ColaSvnContextMenu : IShellExtInit, IContextMenu
    {
        private const string CheckoutAction = "checkout";

        private sealed class MenuAction
        {
            public string Action;
            public string Label;
            public MenuAction(string action, string label)
            {
                Action = action;
                Label = label;
            }
        }

        private static readonly MenuAction[] WcActions =
        {
            new MenuAction("update", "更新"),
            new MenuAction("commit", "提交…"),
            new MenuAction("revert", "还原…"),
            new MenuAction("showlog", "日志"),
            new MenuAction("switch", "切换分支 / 标签…"),
            new MenuAction("cleanup", "清理工作副本…"),
            new MenuAction("repobrowser", "仓库浏览"),
            new MenuAction("main", "主菜单"),
        };

        private string _folderPath = "";
        private readonly List<IntPtr> _bitmaps = new List<IntPtr>();
        private List<string> _actions = new List<string>();

        ~ColaSvnContextMenu()
        {
            foreach (var hbmp in _bitmaps)
            {
                if (hbmp != IntPtr.Zero) Native.DeleteObject(hbmp);
            }
        }

        public int Initialize(IntPtr pidlFolder, IntPtr lpdobj, IntPtr hKeyProgID)
        {
            try
            {
                if (pidlFolder != IntPtr.Zero)
                {
                    var sb = new StringBuilder(260);
                    if (Native.SHGetPathFromIDListW(pidlFolder, sb)) _folderPath = sb.ToString();
                }
            }
            catch
            {
                _folderPath = "";
            }
            return 0; // S_OK
        }

        private static bool HasWorkingCopyAncestor(string dir)
        {
            try
            {
                var cur = string.IsNullOrEmpty(dir) ? null : new DirectoryInfo(dir);
                while (cur != null && cur.Exists)
                {
                    if (Directory.Exists(Path.Combine(cur.FullName, ".svn"))) return true;
                    cur = cur.Parent;
                }
            }
            catch
            {
                /* ignore */
            }
            return false;
        }

        private static string AppDir()
        {
            try
            {
                var loc = typeof(ColaSvnContextMenu).Assembly.Location;
                if (!string.IsNullOrEmpty(loc)) return Path.GetDirectoryName(loc) ?? "";
            }
            catch
            {
                /* ignore */
            }
            return "";
        }

        private static string ExePath()
        {
            return Path.Combine(AppDir(), "ColaSvn.exe");
        }

        private static string IconPath(string actionOrLogo)
        {
            if (actionOrLogo == "logo") return ExePath();
            var name = actionOrLogo == "showlog" ? "log" : actionOrLogo;
            return Path.Combine(AppDir(), "icons", "colored2", name + ".ico");
        }

        private IntPtr CreateIconBitmap(string path)
        {
            try
            {
                if (string.IsNullOrEmpty(path) || (!File.Exists(path) && !path.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)))
                    return IntPtr.Zero;
                var sfi = new Native.SHFILEINFO();
                var res = Native.SHGetFileInfoW(path, 0, ref sfi, (uint)Marshal.SizeOf(typeof(Native.SHFILEINFO)), Native.SHGFI_ICON | Native.SHGFI_SMALLICON);
                if (res == IntPtr.Zero || sfi.hIcon == IntPtr.Zero) return IntPtr.Zero;
                var hIcon = sfi.hIcon;
                try
                {
                    int cx = Math.Max(16, Native.GetSystemMetrics(Native.SM_CXSMICON));
                    int cy = Math.Max(16, Native.GetSystemMetrics(Native.SM_CYSMICON));
                    var hdc = Native.CreateCompatibleDC(IntPtr.Zero);
                    if (hdc == IntPtr.Zero) return IntPtr.Zero;
                    try
                    {
                        var bmi = new Native.BITMAPINFO();
                        bmi.bmiHeader.biSize = (uint)Marshal.SizeOf(typeof(Native.BITMAPINFOHEADER));
                        bmi.bmiHeader.biWidth = cx;
                        bmi.bmiHeader.biHeight = -cy; // top-down
                        bmi.bmiHeader.biPlanes = 1;
                        bmi.bmiHeader.biBitCount = 32;
                        bmi.bmiHeader.biCompression = 0; // BI_RGB
                        IntPtr bits;
                        var hbmp = Native.CreateDIBSection(hdc, ref bmi, 0, out bits, IntPtr.Zero, 0);
                        if (hbmp == IntPtr.Zero) return IntPtr.Zero;
                        var old = Native.SelectObject(hdc, hbmp);
                        Native.DrawIconEx(hdc, 0, 0, hIcon, cx, cy, 0, IntPtr.Zero, Native.DI_NORMAL);
                        Native.SelectObject(hdc, old);
                        _bitmaps.Add(hbmp);
                        return hbmp;
                    }
                    finally
                    {
                        Native.DeleteDC(hdc);
                    }
                }
                finally
                {
                    Native.DestroyIcon(hIcon);
                }
            }
            catch
            {
                return IntPtr.Zero;
            }
        }

        private void InsertItem(IntPtr hMenu, uint pos, uint id, string label, string iconPath)
        {
            // InsertMenuItem 在本机组合 MIIM_ID+MIIM_STRING 会返回 ERROR_INVALID_PARAMETER，
            // 改用 InsertMenu 写入文字和命令号，再用 SetMenuItemInfo 单独挂图标位图。
            bool ok = Native.InsertMenuW(hMenu, pos, 0x400 /* MF_BYPOSITION */ | Native.MF_STRING, new UIntPtr(id), label);
            if (ok)
            {
                var hbmp = CreateIconBitmap(iconPath);
                if (hbmp != IntPtr.Zero)
                {
                    var mii = new Native.MENUITEMINFO();
                    mii.cbSize = (uint)Marshal.SizeOf(typeof(Native.MENUITEMINFO));
                    mii.fMask = Native.MIIM_BITMAP;
                    mii.hbmpItem = hbmp;
                    Native.SetMenuItemInfoW(hMenu, pos, true, ref mii);
                }
            }
        }

        public int QueryContextMenu(IntPtr hmenu, uint indexMenu, uint idCmdFirst, uint idCmdLast, uint uFlags)
        {
            try
            {
                _actions = new List<string>();
                if (string.IsNullOrEmpty(_folderPath)) return 0;
                bool isWc = HasWorkingCopyAncestor(_folderPath);

                var items = new List<MenuAction>();
                if (isWc)
                {
                    items.AddRange(WcActions);
                }
                else
                {
                    items.Add(new MenuAction(CheckoutAction, "检出 / 迁出…"));
                }
                if ((int)idCmdFirst + items.Count > (int)idCmdLast + 1) return 0;

                var subMenu = Native.CreatePopupMenu();
                if (subMenu == IntPtr.Zero) return 0;
                for (int i = 0; i < items.Count; i++)
                {
                    _actions.Add(items[i].Action);
                    InsertItem(subMenu, (uint)i, idCmdFirst + (uint)i, items[i].Label, IconPath(items[i].Action));
                }

                // 顶层父菜单“ColaSvn”，指向动态生成的子菜单。
                const uint MF_POPUP = 0x00000010;
                bool parentOk = Native.InsertMenuW(hmenu, indexMenu, 0x400 /* MF_BYPOSITION */ | MF_POPUP | Native.MF_STRING, new UIntPtr((ulong)subMenu.ToInt64()), "ColaSvn");
                if (parentOk)
                {
                    var logoBmp = CreateIconBitmap(IconPath("logo"));
                    if (logoBmp != IntPtr.Zero)
                    {
                        var pmi = new Native.MENUITEMINFO();
                        pmi.cbSize = (uint)Marshal.SizeOf(typeof(Native.MENUITEMINFO));
                        pmi.fMask = Native.MIIM_BITMAP;
                        pmi.hbmpItem = logoBmp;
                        Native.SetMenuItemInfoW(hmenu, indexMenu, true, ref pmi);
                    }
                }
                return parentOk ? items.Count : 0;
            }
            catch
            {
                return 0;
            }
        }

        public int InvokeCommand(IntPtr pici)
        {
            try
            {
                if (pici == IntPtr.Zero) return unchecked((int)0x80070057);
                var info = (Native.CMINVOKECOMMANDINFOEX)Marshal.PtrToStructure(pici, typeof(Native.CMINVOKECOMMANDINFOEX));
                long verb = info.lpVerb.ToInt64();
                if ((verb >> 16) != 0) return 0; // 字符串 verb，忽略
                int idx = (int)(verb & 0xFFFF);
                if (idx < 0 || idx >= _actions.Count) return unchecked((int)0x80070057);
                var action = _actions[idx];
                var exe = ExePath();
                if (!File.Exists(exe)) return unchecked((int)0x80070002);
                var args = "--action " + action + " --path \"" + _folderPath.Replace("\"", "\\\"") + "\"";
                var psi = new ProcessStartInfo
                {
                    FileName = exe,
                    Arguments = args,
                    UseShellExecute = false,
                    CreateNoWindow = true,
                    WorkingDirectory = AppDir(),
                };
                Process.Start(psi);
                return 0;
            }
            catch
            {
                return unchecked((int)0x80004005);
            }
        }

        public int GetCommandString(UIntPtr idCmd, uint uType, IntPtr pReserved, IntPtr pszName, uint cchMax)
        {
            return 0;
        }
    }
}