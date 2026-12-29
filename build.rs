use std::{env, fs, path::PathBuf, process::Command};

const GPUI_MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
    <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
        <security>
            <requestedPrivileges>
                <requestedExecutionLevel level="asInvoker" uiAccess="false" />
            </requestedPrivileges>
        </security>
    </trustInfo>
    <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
        <application>
            <!-- Windows 10 -->
            <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}" />
        </application>
    </compatibility>
    <application xmlns="urn:schemas-microsoft-com:asm.v3">
        <windowsSettings>
            <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
            <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
            <heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>
        </windowsSettings>
    </application>
    <dependency>
        <dependentAssembly>
            <assemblyIdentity
                type='win32'
                name='Microsoft.Windows.Common-Controls'
                version='6.0.0.0'
                processorArchitecture='*'
                publicKeyToken='6595b64144ccf1df'
            />
        </dependentAssembly>
    </dependency>
</assembly>
"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/markit.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico = manifest_dir.join("assets").join("markit.ico");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let manifest_path = out_dir.join("markit.manifest");
    if fs::write(&manifest_path, GPUI_MANIFEST).is_err() {
        return;
    }
    let manifest_escaped = manifest_path.to_string_lossy().replace('\\', "/");
    let icon_line = if ico.is_file() {
        format!("1 ICON \"{}\"\n", ico.to_string_lossy().replace('\\', "/"))
    } else {
        String::new()
    };

    let rc_path = out_dir.join("markit.rc");
    let rc = format!(
        r#"{icon_line}1 24 "{manifest_escaped}"
1 VERSIONINFO
FILEVERSION 0,8,1,0
PRODUCTVERSION 0,8,1,0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Markit"
      VALUE "FileDescription", "Markit"
      VALUE "FileVersion", "0.8.1.0"
      VALUE "InternalName", "Markit"
      VALUE "OriginalFilename", "Markit.exe"
      VALUE "ProductName", "Markit"
      VALUE "ProductVersion", "0.8.1.0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    if fs::write(&rc_path, rc).is_err() {
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        if let Some(rc_exe) = find_msvc_rc() {
            let res_path = out_dir.join("markit.res");
            let status = Command::new(rc_exe)
                .args(["/nologo", "/fo"])
                .arg(&res_path)
                .arg(&rc_path)
                .status();
            if status.is_ok_and(|s| s.success()) && res_path.is_file() {
                println!("cargo:rustc-link-arg={}", res_path.display());
            }
        }
    } else if target_env == "gnu" {
        let mut embedded = false;
        for windres in ["windres", "x86_64-w64-mingw32-windres"] {
            let obj_path = out_dir.join("markit_res.o");
            let ok = Command::new(windres)
                .arg(&rc_path)
                .arg("-O")
                .arg("coff")
                .arg("-o")
                .arg(&obj_path)
                .status()
                .is_ok_and(|s| s.success());
            if ok && obj_path.is_file() {
                println!("cargo:rustc-link-arg={}", obj_path.display());
                embedded = true;
                break;
            }
        }
        // Fallback when windres is unavailable on GNU hosts: emit a minimal x86_64 COFF
        // `.rsrc` object embedding RT_MANIFEST (type 24, id 1, lang 1033) so comctl32 v6
        // (`TaskDialogIndirect`) loads natively without needing a side-by-side manifest.
        if !embedded {
            let obj_path = out_dir.join("markit_manifest.o");
            if let Ok(()) = fs::write(&obj_path, build_manifest_coff(GPUI_MANIFEST.as_bytes())) {
                println!("cargo:rustc-link-arg={}", obj_path.display());
            }
        }
    }
}

fn build_manifest_coff(manifest: &[u8]) -> Vec<u8> {
    // 3-level resource directory tree:
    //   Root (offset 0, 16+8 = 24 bytes) -> Type 24 (RT_MANIFEST)
    //   Type dir (offset 24, 24 bytes)    -> Name/ID 1 (CREATEPROCESS_MANIFEST_RESOURCE_ID)
    //   Name dir (offset 48, 24 bytes)    -> Lang 0x0409 (en-US)
    //   Data entry (offset 72, 16 bytes)  -> RVA of payload (offset 88)
    //   Payload (offset 88, manifest.len() bytes, aligned to 4)
    let data_offset = 88u32;
    let payload_len = manifest.len() as u32;
    let rsrc_len = data_offset + payload_len;
    let rsrc_padded = (rsrc_len + 3) & !3;

    let mut rsrc = vec![0u8; rsrc_padded as usize];
    let put_u16 = |buf: &mut [u8], off: usize, v: u16| {
        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
    };
    let put_u32 = |buf: &mut [u8], off: usize, v: u32| {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    };

    // Root directory (1 ID entry: type 24 -> offset 24 | 0x8000_0000)
    put_u16(&mut rsrc, 14, 1);
    put_u32(&mut rsrc, 16, 24);
    put_u32(&mut rsrc, 20, 24 | 0x8000_0000);

    // Type directory (1 ID entry: id 1 -> offset 48 | 0x8000_0000)
    put_u16(&mut rsrc, 24 + 14, 1);
    put_u32(&mut rsrc, 24 + 16, 1);
    put_u32(&mut rsrc, 24 + 20, 48 | 0x8000_0000);

    // Name directory (1 ID entry: lang 0x0409 -> data entry offset 72)
    put_u16(&mut rsrc, 48 + 14, 1);
    put_u32(&mut rsrc, 48 + 16, 0x0409);
    put_u32(&mut rsrc, 48 + 20, 72);

    // IMAGE_RESOURCE_DATA_ENTRY (OffsetToData = RVA 88 via IMAGE_REL_AMD64_ADDR32NB)
    put_u32(&mut rsrc, 72, data_offset);
    put_u32(&mut rsrc, 76, payload_len);
    rsrc[data_offset as usize..data_offset as usize + manifest.len()].copy_from_slice(manifest);

    // COFF layout:
    //   20-byte IMAGE_FILE_HEADER
    //   40-byte IMAGE_SECTION_HEADER (.rsrc$01)
    //   rsrc_padded bytes raw data
    //   10-byte relocation (IMAGE_REL_AMD64_ADDR32NB on data entry OffsetToData)
    //   18-byte symbol (.rsrc$01)
    //   4-byte empty string table
    let raw_ptr = 60u32;
    let reloc_ptr = raw_ptr + rsrc_padded;
    let sym_ptr = reloc_ptr + 10;

    let mut out = Vec::with_capacity((sym_ptr + 18 + 4) as usize);
    // IMAGE_FILE_HEADER (AMD64, 1 section, 1 symbol)
    out.extend_from_slice(&0x8664u16.to_le_bytes()); // Machine
    out.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections
    out.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    out.extend_from_slice(&sym_ptr.to_le_bytes()); // PointerToSymbolTable
    out.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
    out.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    out.extend_from_slice(&0u16.to_le_bytes()); // Characteristics

    // IMAGE_SECTION_HEADER ".rsrc$01"
    out.extend_from_slice(b".rsrc$01");
    out.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    out.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    out.extend_from_slice(&rsrc_padded.to_le_bytes()); // SizeOfRawData
    out.extend_from_slice(&raw_ptr.to_le_bytes()); // PointerToRawData
    out.extend_from_slice(&reloc_ptr.to_le_bytes()); // PointerToRelocations
    out.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    out.extend_from_slice(&1u16.to_le_bytes()); // NumberOfRelocations
    out.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
    out.extend_from_slice(&0x4000_0040u32.to_le_bytes()); // CNT_INITIALIZED_DATA | MEM_READ

    // Section raw data
    out.extend_from_slice(&rsrc);

    // IMAGE_RELOCATION: VirtualAddress=72, SymbolTableIndex=0, Type=IMAGE_REL_AMD64_ADDR32NB (3)
    out.extend_from_slice(&72u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());

    // IMAGE_SYMBOL: ".rsrc$01", Value=0, SectionNumber=1, Type=0, StorageClass=3 (STATIC)
    out.extend_from_slice(b".rsrc$01");
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&1i16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.push(3);
    out.push(0);

    // String table size (4 bytes, empty)
    out.extend_from_slice(&4u32.to_le_bytes());
    out
}

fn find_msvc_rc() -> Option<PathBuf> {
    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits) {
        let mut versions: Vec<_> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path().join("x64").join("rc.exe");
                p.is_file().then_some((e.file_name(), p))
            })
            .collect();
        versions.sort_by(|a, b| b.0.cmp(&a.0));
        if let Some((_, p)) = versions.into_iter().next() {
            return Some(p);
        }
    }
    None
}
