//! An image whose memory the system refuses is `EOutOfMemory`, although no limit is set
//! (`docs/spec/stdlib/Puy.Imaging/README.md` 5.2): the buffers of `Puy.Imaging` are reserved
//! under the mark of `puy_host::alloc` (`docs/design/host-interface.md` 3.8). A test of its own,
//! as the global allocator here refuses large blocks as a system without room would. The copy of
//! an array of numbers for an extension function is reserved the same way (`Puy.Bytes`).

#![cfg(not(target_family = "wasm"))]

use std::process::Command;

mod small_system;

#[global_allocator]
static ALLOC: small_system::SmallSystem = small_system::SmallSystem;

/// Runs with room for two large blocks: the pixels of `Img` and one more.
const PROGRAM: &str = "program Refused;
uses System.SysUtils, Puy.Bytes, Puy.Imaging;

procedure Check(const Name: string; const Body: TProc);
begin
  try
    Body();
    WriteLn(Name, ': no error');
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure CheckAll(Img: TPixelImage; const Png, Jpeg: TBytes);
begin
  var Other := TPixelImage.Create(1024, 512);
  Check('crop', procedure begin Img.Crop(0, 0, 1024, 500); end);
  Check('rotate', procedure begin Img.Rotate90; end);
  Check('flip', procedure begin Img.FlipVertical; end);
  Check('resize', procedure begin Img.Resize(1024, 500); end);
  Check('encode PNG', procedure begin Img.EncodePng; end);
  Check('decode PNG', procedure begin TPixelImage.Decode(Png); end);
  Check('decode JPEG', procedure begin TPixelImage.Decode(Jpeg); end);
  WriteLn('kept: ', Other.Width);
end;

// The arrays take the room: there is none for the copy an extension function reads
procedure CheckNumbers;
begin
  var Values, Other: TArray<Int64>;
  SetLength(Values, 128 * 1024);
  SetLength(Other, 128 * 1024);
  Check('numbers', procedure begin ArrayToBytes(Values); end);
  WriteLn('kept: ', Length(Other));
end;

begin
  WriteLn;
  CheckNumbers;
  var Img := TPixelImage.Create(1024, 512);
  Img.Colors[1023, 0] := TRgbaColor.Create(7, 8, 9);
  CheckAll(Img, Img.EncodePng, Img.EncodeJpeg);
  WriteLn('still usable: ', Img.Rotate90.Colors[511, 1023].G);
end.
";

const EXPECTED: &str = "
numbers: EOutOfMemory: out of memory
kept: 131072
crop: EOutOfMemory: out of memory
rotate: EOutOfMemory: out of memory
flip: EOutOfMemory: out of memory
resize: EOutOfMemory: out of memory
encode PNG: EOutOfMemory: out of memory
decode PNG: EOutOfMemory: out of memory
decode JPEG: EOutOfMemory: out of memory
kept: 1024
still usable: 8
";

// Work on an image raises the exception where the system refuses its first large buffer, and the
// image can be used after. (Writing JPEG is not shown: the buffer for so plain an image is
// small.) In a child process (as in `allocator.rs`), since a refusal outside the mark ends the
// process with F0003.
#[test]
fn refused_image_is_out_of_memory() {
    if std::env::var_os("PUY_ALLOC_CASE").is_some() {
        small_system::run(PROGRAM, Vec::new(), 2);
        return;
    }
    let out = Command::new(std::env::current_exe().expect("test executable"))
        .args(["refused_image_is_out_of_memory", "--exact", "--nocapture"])
        .env("PUY_ALLOC_CASE", "imaging")
        .output()
        .expect("spawn the test executable");
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    assert!(stdout.contains(EXPECTED), "{stdout}\n{stderr}");
}
