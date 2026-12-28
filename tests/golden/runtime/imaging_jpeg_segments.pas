program ImagingJpegSegments;

// What the segments of applications in a JPEG change: the orientation in Exif data
// (docs/spec/stdlib/Puy.Imaging/Files.md 2), and whether the components are RGB or YCbCr
// (JpegRead.md 1).

uses
  Puy.Imaging,
  System.SysUtils;

function Join(const A, B: TBytes): TBytes;
begin
  Result := Copy(A);
  SetLength(Result, Length(A) + Length(B));
  for var I := 0 to High(B) do
    Result[Length(A) + I] := B[I];
end;

function Segment(Marker: Byte; const Data: TBytes): TBytes;
begin
  var Size := Length(Data) + 2;
  Result := Join([$FF, Marker, Size shr 8, Size and 255], Data);
end;

// Between the markers of the start and of the end
function Jpeg(const Parts: TArray<TBytes>): TBytes;
begin
  Result := [$FF, $D8];
  for var P in Parts do
    Result := Join(Result, P);
  Result := Join(Result, [$FF, $D9]);
end;

procedure ShowGray(const Name: string; const Data: TBytes);
begin
  var Info := TPixelImage.ReadInfo(Data);
  Write(Name, ': ', Info.Width, ' x ', Info.Height, ', orientation ', Info.Orientation, ';');
  for var Keep := False to True do
  begin
    var Options := Default(TImageReadOptions);
    Options.KeepOrientation := Keep;
    var Img := TPixelImage.Decode(Data, Options);
    Write(' ', Img.Width, ' x ', Img.Height, ' from ', Img.Colors[0, 0].R);
    Write(' to ', Img.Colors[Img.Width - 1, Img.Height - 1].R);
  end;
  WriteLn;
end;

// One pixel whose components are 143, 128 and 120
procedure ShowColor(const Name: string; const Before, Tables, Ids: TBytes);
begin
  var Frame: TBytes := [8, 0, 1, 0, 1, 3];
  var Scan: TBytes := [3];
  for var Id in Ids do
  begin
    Frame := Join(Frame, [Id, $11, 0]);
    Scan := Join(Scan, [Id, 0]);
  end;
  var Data: TBytes := [%10111100, %01001110];
  var All := Jpeg(
    [
      Before,
      Tables,
      Segment($C0, Frame),
      Segment($DA, Join(Scan, [0, 63, 0])),
      Data
    ]
  );
  var C := TPixelImage.Decode(All).Colors[0, 0];
  WriteLn(Name, ': ', C.R, ' ', C.G, ' ', C.B, ' ', C.A);
end;

begin
  var Steps := Segment($DB, Join([0], TEncoding.ASCII.GetBytes(StringOfChar(#8, 64))));
  // 0: the same as the last block; 10: a difference of 4 bits
  var Dc := Segment($C4, [0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4]);
  // 0: the end of the block
  var Ac := Segment($C4, [$10, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
  var Tables := Join(Join(Steps, Dc), Ac);

  // 16 x 8 pixels of gray: a block of 128 and one of 143
  var Gray := Join(Tables, Segment($C0, [8, 0, 8, 0, 16, 1, 1, $11, 0]));
  Gray := Join(Gray, Join(Segment($DA, [1, 1, 0, 0, 63, 0]), [%00101111, %01111111]));
  var Exif: TBytes := [$45, $78, $69, $66, 0, 0, $4D, $4D, 0, 42, 0, 0, 0, 8, 0, 1];
  Exif := Join(Exif, [1, $12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0]);
  var Turned := Copy(Exif);
  Turned[25] := 3;
  var Broken := Copy(Exif);
  Broken[6] := 0;
  var Other := Segment($E1, TEncoding.ASCII.GetBytes('http://ns.adobe.com/xap/1.0/'));

  ShowGray('no Exif', Jpeg([Gray]));
  ShowGray('6', Jpeg([Segment($E1, Exif), Gray]));
  ShowGray('3', Jpeg([Segment($E1, Turned), Gray]));
  ShowGray('after XMP', Jpeg([Other, Segment($E1, Exif), Gray]));
  ShowGray('the first counts', Jpeg([Segment($E1, Turned), Segment($E1, Exif), Gray]));
  ShowGray('broken', Jpeg([Segment($E1, Broken), Gray]));
  ShowGray('after the scan', Jpeg([Gray, Segment($E1, Exif)]));

  var Rgb: TBytes := [Ord('R'), Ord('G'), Ord('B')];
  var Jfif := Segment($E0, [$4A, $46, $49, $46, 0, 1, 2, 0, 0, 1, 0, 1, 0, 0]);
  var Adobe: TBytes := [$41, $64, $6F, $62, $65, 0, 100, 0, 0, 0, 0, 0];
  ShowColor('numbers', nil, Tables, [1, 2, 3]);
  ShowColor('letters', nil, Tables, Rgb);
  ShowColor('letters in JFIF', Jfif, Tables, Rgb);
  ShowColor('numbers, Adobe 0', Segment($EE, Adobe), Tables, [1, 2, 3]);
  ShowColor('JFIF, Adobe 0', Join(Jfif, Segment($EE, Adobe)), Tables, [1, 2, 3]);
  Adobe[11] := 1;
  ShowColor('letters, Adobe 1', Segment($EE, Adobe), Tables, Rgb);
end.
