program ImagingIsolateMoves;

// The pixels of an image an isolate returns, and of a temporary image given to TShared<T>, move
// without being copied (docs/spec/isolates.md 3.2, 5.2): the peak of the process grows by about
// one image, where a copy needs two. Through the puy command, whose host measures the memory of
// the process. An image a method captured is copied, which shows that the peak would tell. Last,
// turning, mirroring and cropping an image (docs/spec/stdlib/Puy.Imaging/README.md 5.2).

uses
  System.SysUtils, Puy.Imaging, Puy.Isolates, Puy.Runtime;

const
  Side = 2000;
  ImageBytes = Side * Side * 4;

function Make: TPixelImage;
begin
  Result := TPixelImage.Create(Side, Side);
  Result.Colors[Side - 1, Side - 1] := TRgbaColor.Create(1, 2, 3);
end;

// How many images' worth the peak has grown since the use of memory was Before
function Images(Before: Int64): string;
begin
  Result := Format('%.1f', [(TMemory.Peak - Before) / ImageBytes]);
end;

procedure Returned;
begin
  var Before := TMemory.Used;
  var Img := TIsolate.Run<TPixelImage>(function: TPixelImage begin Result := Make; end).Value;
  WriteLn('returned: ', Images(Before), ', ', Img.Colors[Side - 1, Side - 1].B);
end;

procedure Frozen;
begin
  var Before := TMemory.Used;
  var Shared := TShared<TPixelImage>.Create(Make);
  WriteLn('frozen: ', Images(Before), ', ', Length(Shared.Value.Pixels));
end;

procedure Captured;
begin
  var Before := TMemory.Used;
  var Img := Make;
  var Width := TIsolate.Run<Integer>(function: Integer begin Result := Img.Width; end).Value;
  WriteLn('captured: ', Images(Before), ', ', Width);
end;

// Turning, mirroring and cropping make the new image only: the old pixels are read where they
// are. The three results live until the end of the routine, so the peak is three images
procedure Turned;
begin
  var Img := Make;
  var Before := TMemory.Used;
  var Width := Img.Rotate90.Width;
  Inc(Width, Img.FlipVertical.Width);
  Inc(Width, Img.Crop(0, 0, Side, Side).Width);
  WriteLn('turned: ', Images(Before), ', ', Width);
end;

begin
  Returned;
  Frozen;
  Captured;
  Turned;
end.
