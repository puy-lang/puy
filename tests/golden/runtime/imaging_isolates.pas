program ImagingIsolates;

// TPixelImage is a record, so it goes to an isolate and back as it is and can be frozen
// (docs/spec/stdlib/Puy.Imaging/README.md 6). What an isolate gets is a copy.

uses
  System.SysUtils, Puy.Imaging, Puy.Isolates;

begin
  var Img := TPixelImage.Create(2, 1);
  Img.Colors[0, 0] := TRgbaColor.Create(1, 2, 3, 4);
  Img.Colors[1, 0] := TRgbaColor.Create(5, 6, 7, 8);

  var Turned := TIsolate.Run<TPixelImage>(
    function: TPixelImage
    begin
      Result := Img.Rotate90;
      var P := Img.Pixels;
      P[0] := 100;
    end);
  var Back := Turned.Value;
  WriteLn(Back.Width, 'x', Back.Height, ' ', Back.Colors[0, 0].R, ' ', Back.Colors[0, 1].A);
  WriteLn('not changed: ', Img.Colors[0, 0].R);

  var Shared := TShared<TPixelImage>.Create(Img.FlipHorizontal);
  var First := TIsolate.Run<Integer>(
    function: Integer
    begin
      Result := Shared.Value.Colors[0, 0].R;
    end);
  WriteLn('shared: ', First.Value);
end.
