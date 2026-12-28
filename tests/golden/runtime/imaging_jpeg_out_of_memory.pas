program ImagingJpegOutOfMemory;

// Reading JPEG raises EOutOfMemory before the work when it does not fit in what is left to the
// isolate (docs/spec/stdlib/Puy.Imaging/README.md 5.2, JpegRead.md 4).

uses
  Puy.Imaging,
  Puy.Runtime,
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

procedure Check(const Name: string; Room: Int64; const Data: TBytes);
begin
  TMemory.SetIsolateLimit(TMemory.IsolateUsed + Room);
  try
    WriteLn(Name, ': ', TPixelImage.Decode(Data).Width);
  except
    on E: EOutOfMemory do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
  TMemory.SetIsolateLimit(0);
end;

begin
  // 1000 x 1000 pixels: 4000000 bytes, and 1000000 bytes of samples of each component. Every bit of
  // the data is the end of a block or a difference of 0
  var Parts := Segment($DB, Join([0], TEncoding.ASCII.GetBytes(StringOfChar(#1, 64))));
  Parts := Join(Parts, Segment($C4, [$00, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
  Parts := Join(Parts, Segment($C4, [$10, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
  var Data: TBytes;
  SetLength(Data, 3 * 125 * 125 * 2 div 8 + 1);
  var Gray := Jpeg(
    [
      Parts,
      Segment($C0, [8, 1000 shr 8, 1000 and 255, 1000 shr 8, 1000 and 255, 1, 1, $11, 0]),
      Segment($DA, [1, 1, 0, 0, 63, 0]),
      Data
    ]
  );
  var Head: TBytes := [8, 1000 shr 8, 1000 and 255, 1000 shr 8, 1000 and 255, 3];
  Head := Join(Head, [1, $11, 0, 2, $11, 0, 3, $11, 0]);
  var Colors := Jpeg(
    [Parts, Segment($C0, Head), Segment($DA, [3, 1, 0, 2, 0, 3, 0, 0, 63, 0]), Data]
  );
  var Progressive := Jpeg(
    [
      Parts,
      Segment($C2, Head),
      Segment($DA, [3, 1, 0, 2, 0, 3, 0, 0, 0, 0]),
      Data
    ]
  );
  Check('gray', 4900000, Gray);
  Check('gray with room', 6500000, Gray);
  Check('colors', 6900000, Colors);
  Check('colors with room', 8500000, Colors);
  Check('progressive', 6900000, Progressive);
  Check('progressive with room', 8500000, Progressive);
end.
