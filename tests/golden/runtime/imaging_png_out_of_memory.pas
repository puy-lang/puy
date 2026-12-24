program ImagingPngOutOfMemory;

// Reading and writing PNG raise EOutOfMemory before the work when it does not fit in what is left
// to the isolate (docs/spec/stdlib/Puy.Imaging/README.md 5.2).

uses
  Puy.Imaging,
  Puy.Runtime,
  System.SysUtils;

procedure Check(const Name: string; Room: Int64; const Body: TProc);
begin
  TMemory.SetIsolateLimit(TMemory.IsolateUsed + Room);
  try
    Body();
    WriteLn(Name, ': no error');
  except
    on E: EOutOfMemory do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
  TMemory.SetIsolateLimit(0);
end;

begin
  // 4000000 bytes of pixels
  var Img := TPixelImage.Create(1000, 1000);
  var Data := Img.EncodePng;
  Check(
    'decode',
    3900000,
    procedure
    begin
      TPixelImage.Decode(Data);
    end
  );
  Check(
    'decode with room',
    6000000,
    procedure
    begin
      TPixelImage.Decode(Data);
    end
  );
  Check(
    'encode',
    3900000,
    procedure
    begin
      Img.EncodePng;
    end
  );
  Check(
    'encode with room',
    8000000,
    procedure
    begin
      Img.EncodePng;
    end
  );
end.
