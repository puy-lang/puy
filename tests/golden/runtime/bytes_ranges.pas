program BytesRangesCase;

// The ranges of Puy.Bytes out of their arrays (docs/spec/stdlib/Puy.Bytes/README.md 1): each
// function raises ERangeError, whatever the bytes are, and MaxInt does not overflow.
uses
  Puy.Bytes, System.SysUtils;

type
  TCheck = reference to procedure;

procedure Check(const Name: string; const Run: TCheck);
begin
  try
    Run();
    WriteLn(Name, ': no error');
  except
    on E: ERangeError do
      WriteLn(Name, ': ', E.Message);
  end;
end;

begin
  var A: TBytes := [1, 2, 3];
  var B: TBytes := [1, 2, 3, 4];

  Check('equal A', procedure begin BytesEqual(A, 1, B, 0, 3) end);
  Check('equal B', procedure begin BytesEqual(B, 0, A, 1, 3) end);
  Check('equal negative count', procedure begin BytesEqual(A, 0, B, 0, -1) end);
  Check('equal empty past the end', procedure begin BytesEqual(A, 4, B, 0, 0) end);
  Check('compare A', procedure begin BytesCompare(A, 0, 4, B, 0, 4) end);
  Check('compare B', procedure begin BytesCompare(A, 0, 3, B, -1, 2) end);
  Check('index byte from', procedure begin BytesIndexOf(A, 1, 4) end);
  Check('index byte from negative', procedure begin BytesIndexOf(A, 1, -1) end);
  Check('index byte range', procedure begin BytesIndexOf(A, 1, 2, MaxInt) end);
  Check('index bytes from', procedure begin BytesIndexOf(A, B, MaxInt) end);
  Check('index bytes range', procedure begin BytesIndexOf(A, B, MaxInt, MaxInt) end);
  Check('last index byte', procedure begin BytesLastIndexOf(A, 1, 0, 4) end);
  Check('last index bytes', procedure begin BytesLastIndexOf(A, [], 1, 3) end);
  Check('starts', procedure begin BytesStartsWith(A, [], 0, 4) end);
  Check('ends', procedure begin BytesEndsWith(A, [], 3, 1) end);
end.
