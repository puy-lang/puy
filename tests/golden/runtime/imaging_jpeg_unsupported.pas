program ImagingJpegUnsupported;

// JPEG is told by its first bytes, but cannot be read (M7-58) or written (M7-59) yet
// (docs/spec/stdlib/Puy.Imaging/Files.md).

uses
  Puy.Imaging,
  System.Classes,
  System.SysUtils;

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

begin
  Check(
    'info',
    procedure
    begin
      TPixelImage.ReadInfo([$FF, $D8, $FF, $E0]);
    end
  );
  Check(
    'decode',
    procedure
    begin
      TPixelImage.Decode([$FF, $D8, $FF, $E0]);
    end
  );
  Check(
    'cut',
    procedure
    begin
      TPixelImage.Decode([$FF, $D8]);
    end
  );
  var Img := TPixelImage.Create(1, 1);
  Check(
    'save',
    procedure
    begin
      Img.SaveToFile('image.jpg');
    end
  );
  var S := TMemoryStream.Create;
  Check(
    'stream',
    procedure
    begin
      Img.SaveToStream(S, TImageFormat.Jpeg);
    end
  );
  WriteLn(S.Size);
end.
