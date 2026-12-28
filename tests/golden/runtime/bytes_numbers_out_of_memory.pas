program BytesNumbersOutOfMemoryCase;

// The conversions of Puy.Bytes when the memory limit of the isolate does not hold their result:
// EOutOfMemory, which can be caught, whether the array is made by a copy (Integer) or of the
// buffer itself (Int64); into an existing array they need no more than a piece. The memory a
// conversion holds besides its result is counted too, before it is allocated.
uses
  Puy.Bytes, Puy.Runtime, System.SysUtils;

type
  TCheck = reference to procedure;

procedure Check(const Name: string; const Run: TCheck);
begin
  try
    Run();
    WriteLn(Name, ': no error');
  except
    on E: EOutOfMemory do
      WriteLn(Name, ': ', E.ClassName);
  end;
end;

begin
  var Data: TBytes;
  SetLength(Data, 1024 * 1024);
  var Values := BytesToIntegers(Data);
  TMemory.SetIsolateLimit(TMemory.IsolateUsed + 256 * 1024);
  Check('Integer', procedure begin BytesToIntegers(Data) end);
  Check('Int64', procedure begin BytesToInt64s(Data) end);
  Check('bytes', procedure begin ArrayToBytes(Values) end);
  Check('into values', procedure begin BytesToArray(Data, 0, Values, 0, Length(Values)) end);
  Check('into bytes', procedure begin ArrayToBytes(Values, 0, Length(Values), Data, 0) end);

  // Room for the result (1 MiB for the array and for the bytes), but not for the copy too
  TMemory.SetIsolateLimit(TMemory.IsolateUsed + 1536 * 1024);
  Check('Integer and its copy', procedure begin BytesToIntegers(Data) end);
  Check('range and its copy', procedure begin BytesToIntegers(Data, 0, Length(Values)) end);
  Check('bytes and the copy', procedure begin ArrayToBytes(Values) end);
  Check('bytes of a range', procedure begin ArrayToBytes(Values, 0, Length(Values)) end);

  // Room for one copy, but not for the two a range takes
  TMemory.SetIsolateLimit(TMemory.IsolateUsed + 2560 * 1024);
  Check('Integer with room', procedure begin BytesToIntegers(Data) end);
  Check('bytes with room', procedure begin ArrayToBytes(Values) end);
  Check('range without room', procedure begin ArrayToBytes(Values, 0, Length(Values)) end);
end.
