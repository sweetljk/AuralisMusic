use image::{
    codecs::{
        ico::{IcoEncoder, IcoFrame},
        png::PngEncoder,
    },
    imageops::{self, FilterType},
    ExtendedColorType, ImageEncoder, Rgba, RgbaImage,
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn build_icons(out: &Path) -> image::ImageResult<()> {
    let source = image::open("assets/logo.png")?;
    // The landscape artwork has transparent side margins. Keep the full wave
    // at its original aspect ratio when packaging the square application icons.
    let side = source.width().min(source.height());
    let x = (source.width() - side) / 2;
    let y = (source.height() - side) / 2;
    let mut square = source.crop_imm(x, y, side, side).into_rgba32f();
    // Filter premultiplied colors so hidden RGB in transparent pixels cannot
    // leave a dark outline on the narrow bars, especially at 16 and 20 px.
    for pixel in square.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        *pixel = Rgba([r * a, g * a, b * a, a]);
    }
    let mut frames = Vec::new();
    let apple = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos");
    let mut icns = b"icns\0\0\0\0".to_vec();
    // Generate each scale directly from the original transparent PNG.
    for size in [16u32, 20, 24, 32, 40, 48, 64, 96, 128, 256, 512, 1024] {
        if !apple && size > 256 {
            break;
        }
        if apple && !size.is_power_of_two() {
            continue;
        }
        let scaled = if size == 16 || (apple && size <= 64) {
            // Leave a full pixel around small Mac icons. At the other
            // platforms' smallest size, align the gaps with pixel centers.
            let inset = if apple {
                side.div_ceil(size - 2)
            } else {
                side / (2 * size)
            };
            let width = side + 2 * inset;
            let mut padded = image::Rgba32FImage::new(width, width);
            imageops::replace(&mut padded, &square, inset.into(), inset.into());
            imageops::resize(&padded, size, size, FilterType::Lanczos3)
        } else {
            imageops::resize(&square, size, size, FilterType::Lanczos3)
        };
        let pixels = RgbaImage::from_fn(size, size, |x, y| {
            let [r, g, b, a] = scaled.get_pixel(x, y).0;
            // Lanczos can leave faint edge pixels even outside the artwork.
            let border = x == 0 || y == 0 || x + 1 == size || y + 1 == size;
            if a <= 4. / 255. || (apple && border) {
                return Rgba([0; 4]);
            }
            let channel = |c: f32| (c / a * 255.).round() as u8;
            Rgba([channel(r), channel(g), channel(b), (a * 255.).round() as u8])
        });
        let mut png = Vec::new();
        PngEncoder::new(&mut png).write_image(&pixels, size, size, ExtendedColorType::Rgba8)?;
        if size == 256 {
            fs::write(out.join("logo.png"), &png)?;
        }
        if apple {
            // PNG-based ICNS representations for both standard and Retina displays.
            let kinds: &[&[u8; 4]] = match size {
                16 => &[b"icp4"],
                32 => &[b"icp5", b"ic11"],
                64 => &[b"ic12"],
                128 => &[b"ic07"],
                256 => &[b"ic08", b"ic13"],
                512 => &[b"ic09", b"ic14"],
                1024 => &[b"ic10"],
                _ => unreachable!(),
            };
            for &kind in kinds {
                icns.extend_from_slice(kind);
                icns.extend_from_slice(&((png.len() + 8) as u32).to_be_bytes());
                icns.extend_from_slice(&png);
            }
            continue;
        }
        frames.push(IcoFrame::with_encoded(
            png,
            size,
            size,
            ExtendedColorType::Rgba8,
        )?);
    }
    if apple {
        let len = icns.len() as u32;
        icns[4..8].copy_from_slice(&len.to_be_bytes());
        fs::write(out.join("AuralisMusic.icns"), icns)?;
        return Ok(());
    }
    IcoEncoder::new(fs::File::create(out.join("logo.ico"))?).encode_images(&frames)
}

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=assets/AuralisMusic.rc");
    println!("cargo:rerun-if-changed=assets/logo.png");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    build_icons(&out).expect("Build application icons from assets/logo.png");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let obj = out.join("logo.o");
    // Use the same Cargo version as the About page in both Windows resource compilers.
    fs::write(
        out.join("auralis-version.h"),
        format!(
            "#define AURALIS_VERSION_NUM {},{},{},0\n#define AURALIS_VERSION_STR \"{}\"\n",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH"),
            env!("CARGO_PKG_VERSION"),
        ),
    )
    .expect("Write Windows version header");
    if env::var("TARGET").unwrap().ends_with("windows-gnu") {
        assert!(Command::new("windres")
            .arg("-I")
            .arg(&out)
            .args(["-i", "assets/AuralisMusic.rc", "-O", "coff", "-o"])
            .arg(&obj)
            .status()
            .expect("Install MinGW windres")
            .success());
        println!("cargo:rustc-link-arg-bin=AuralisMusic={}", obj.display());
    } else if env::var("TARGET").unwrap().ends_with("windows-msvc") {
        let res = out.join("AuralisMusic.res");
        assert!(Command::new("rc.exe")
            .args(["/nologo", "/i"])
            .arg(&out)
            .arg("/fo")
            .arg(&res)
            .arg("assets/AuralisMusic.rc")
            .status()
            .expect("Windows SDK rc.exe")
            .success());
        println!("cargo:rustc-link-arg-bin=AuralisMusic={}", res.display());
    }
}
