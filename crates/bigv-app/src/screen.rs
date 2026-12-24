//! 截取主屏幕，缩小后编码成 JPEG。图片只在内存里，用完即丢。目前只有 Windows 实现。

pub const SUPPORTED: bool = cfg!(windows);

#[cfg(not(windows))]
pub fn capture() -> Result<Vec<u8>, String> {
    Err("只支持 Windows".into())
}

#[cfg(windows)]
pub fn capture() -> Result<Vec<u8>, String> {
    let (pixels, width, height) = windows::primary_screen()?;
    // 独占全屏的游戏和受保护的画面截出来是黑的。
    if pixels
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| pixel[..3] == [0; 3])
    {
        return Err("截到的画面全黑，游戏可能是独占全屏，请改用无边框窗口".into());
    }
    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, 75)
        .encode(&pixels, width, height, jpeg_encoder::ColorType::Bgra)
        .map_err(|error| format!("压缩截图失败：{error}"))?;
    Ok(jpeg)
}

#[cfg(windows)]
mod windows {
    use std::ptr;
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, GetDC, HALFTONE, HDC, ReleaseDC, SRCCOPY, SelectObject,
        SetStretchBltMode, StretchBlt,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

    /// 看懂画面够用，又不至于让请求太大。
    const MAX_WIDTH: i32 = 1_024;

    /// 返回 BGRA 像素和尺寸。
    pub fn primary_screen() -> Result<(Vec<u8>, u16, u16), String> {
        // SAFETY: 空句柄表示整个屏幕；取得的设备上下文在返回前释放。
        unsafe {
            let screen = GetDC(ptr::null_mut());
            if screen.is_null() {
                return Err("读取屏幕失败".into());
            }
            let result = copy(screen);
            ReleaseDC(ptr::null_mut(), screen);
            result
        }
    }

    /// # Safety
    /// `screen` 必须是有效的屏幕设备上下文。
    unsafe fn copy(screen: HDC) -> Result<(Vec<u8>, u16, u16), String> {
        // SAFETY: 所有句柄都在本函数内创建并释放；位图内存在 DeleteObject 之前读完。
        unsafe {
            let (full_width, full_height) =
                (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            if full_width <= 0 || full_height <= 0 {
                return Err("没有可用的屏幕".into());
            }
            let width = full_width.min(MAX_WIDTH);
            let height = (full_height * width / full_width).max(1);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    // 负数表示从上到下存放。
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let memory = CreateCompatibleDC(screen);
            let mut bits = ptr::null_mut();
            let bitmap =
                CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            if memory.is_null() || bitmap.is_null() || bits.is_null() {
                DeleteObject(bitmap);
                DeleteDC(memory);
                return Err("读取屏幕失败".into());
            }
            let previous = SelectObject(memory, bitmap);
            SetStretchBltMode(memory, HALFTONE);
            let copied = StretchBlt(
                memory,
                0,
                0,
                width,
                height,
                screen,
                0,
                0,
                full_width,
                full_height,
                SRCCOPY,
            );
            GdiFlush();
            let pixels =
                std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize)
                    .to_vec();
            SelectObject(memory, previous);
            DeleteObject(bitmap);
            DeleteDC(memory);
            if copied == 0 {
                return Err("读取屏幕失败".into());
            }
            Ok((pixels, width as u16, height as u16))
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn the_primary_screen_becomes_a_jpeg() {
        // CI 的桌面可能是黑屏，此时应当说明原因而不是返回一张没用的图。
        match super::capture() {
            Ok(jpeg) => assert_eq!(jpeg[..2], [0xff, 0xd8]),
            Err(error) => assert!(error.contains("全黑"), "{error}"),
        }
    }
}
