// puy-test: no-clock
program ZipWriteErrors;

// The writer's errors (spec/stdlib/System.Zip/README.md 2, 3, 4.1, 8): the modes, the methods
// other than stored and DEFLATE, the names and comments that are not ASCII without
// UTF8Support, the lengths of the fields, the indexes, a nil stream; the entry that failed is not
// in the archive (a deflated one whose source fails as well). A comment that is not ASCII on an
// entry read without bit 11 sets the bit when the name is UTF-8, and fails when it is not; more
// than 65535 entries (read through Zip64) fail at Close. Without a clock, Add of bytes writes
// 1980-01-01 00:00.
uses
  System.SysUtils, System.Classes, System.Zip;

type
  // A source that gives some bytes, then fails
  TFailingStream = class(TStream)
  private
    FLeft: Integer;
  public
    constructor Create;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

constructor TFailingStream.Create;
begin
  inherited Create;
  FLeft := 100000;
end;

function TFailingStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if FLeft = 0 then
    raise EReadError.Create('the source failed');
  Result := Count;
  if Result > FLeft then
    Result := FLeft;
  for var I := 0 to Result - 1 do
    Buffer[Offset + I] := Byte((I * 31) and $FF);
  Dec(FLeft, Result);
end;

function TFailingStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EWriteError.Create('read-only');
end;

function TFailingStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  Result := 0;
end;

procedure Put32(var B: TBytes; P: Integer; Value: Int64);
begin
  for var I := 0 to 3 do
    B[P + I] := Byte((Value shr (8 * I)) and $FF);
end;

// An archive of Count empty stored entries with empty names (all at one local header), with the
// Zip64 records that hold the count.
function ManyEntries(Count: Integer): TBytes;
begin
  var Dir := 30 + 46 * Count;
  SetLength(Result, Dir + 56 + 20 + 22);
  Put32(Result, 0, $04034B50);
  Result[4] := 20;
  for var I := 0 to Count - 1 do
  begin
    var P := 30 + 46 * I;
    Put32(Result, P, $02014B50);
    Result[P + 4] := 20;
    Result[P + 6] := 20;
  end;
  Put32(Result, Dir, $06064B50);
  Put32(Result, Dir + 4, 44);
  Result[Dir + 12] := 45;
  Result[Dir + 14] := 45;
  Put32(Result, Dir + 24, Count);
  Put32(Result, Dir + 32, Count);
  Put32(Result, Dir + 40, 46 * Count);
  Put32(Result, Dir + 48, 30);
  var L := Dir + 56;
  Put32(Result, L, $07064B50);
  Put32(Result, L + 8, Dir);
  Put32(Result, L + 16, 1);
  var E := L + 20;
  Put32(Result, E, $06054B50);
  Put32(Result, E + 8, $FFFFFFFF);
  Put32(Result, E + 12, $FFFFFFFF);
  Put32(Result, E + 16, $FFFFFFFF);
end;

procedure Show(const What: string; E: Exception);
begin
  WriteLn(What, ': ', E.ClassName, ': ', E.Message);
end;

begin
  var Zip := TZipFile.Create;
  var Data: TBytes := [1, 2, 3];
  try
    Zip.Add(Data, 'a');
  except
    on E: Exception do
      Show('closed', E);
  end;
  try
    Zip.UTF8Support := False;
  except
    on E: Exception do
      Show('UTF8Support when closed', E);
  end;

  var S := TBytesStream.Create;
  Zip.Open(S, TZipMode.zmWrite);
  Zip.Add(Data, 'first.bin', TZipCompression.zcStored);
  WriteLn('no clock: ', IntToHex(Zip.FileInfo[0].ModifiedDateTime, 8));
  var Methods: TArray<TZipCompression> := [TZipCompression.zcShrunk,
    TZipCompression.zcDeflate64, TZipCompression.zcLZMA];
  for var C in Methods do
    try
      Zip.Add(Data, 'x', C);
    except
      on E: Exception do
        Show('method ' + IntToStr(Ord(C)), E);
    end;
  try
    Zip.Add(TStream(nil), 'nil');
  except
    on E: Exception do
      Show('nil stream', E);
  end;
  try
    Zip.Add(Data, StringOfChar('n', 65536));
  except
    on E: Exception do
      WriteLn('long name: ', E.ClassName, ': ', Copy(E.Message, Length(E.Message) - 30, 31));
  end;
  try
    Zip.Comment := StringOfChar('c', 65536);
  except
    on E: Exception do
      Show('long comment', E);
  end;
  try
    Zip.FileComment[1] := 'x';
  except
    on E: Exception do
      Show('FileComment[1]', E);
  end;
  try
    WriteLn(Zip.FileComment[-1]);
  except
    on E: Exception do
      Show('FileComment[-1]', E);
  end;
  try
    Zip.UTF8Support := True;
  except
    on E: Exception do
      Show('UTF8Support with an entry', E);
  end;
  // An empty name is written as it is
  Zip.Add(Data, '', TZipCompression.zcStored);
  WriteLn('entries: ', Zip.FileCount);
  Zip.Close;

  S := TBytesStream.Create;
  Zip.Open(S, TZipMode.zmWrite);
  Zip.UTF8Support := False;
  try
    Zip.Add(Data, 'caf'#$E9'.txt');
  except
    on E: Exception do
      Show('name without UTF-8', E);
  end;
  Zip.Add(Data, 'plain.txt', TZipCompression.zcStored);
  try
    Zip.FileComment[0] := #$65E5;
  except
    on E: Exception do
      Show('entry comment without UTF-8', E);
  end;
  try
    Zip.Comment := #$65E5;
  except
    on E: Exception do
      Show('comment without UTF-8', E);
  end;
  Zip.Close;
  S.Position := 0;
  Zip.Open(S, TZipMode.zmRead);
  WriteLn('written: ', Zip.FileCount, ' ', Zip.FileNames[0], ' flag ', Zip.FileInfo[0].Flag);
  Zip.Close;

  try
    Zip.Open(TStream(nil), TZipMode.zmWrite);
  except
    on E: Exception do
      Show('nil archive', E);
  end;
  try
    Zip.Open(TBytesStream.Create(Data), TZipMode.zmReadWrite);
  except
    on E: Exception do
      Show('read-write of a broken archive', E);
  end;
  WriteLn('mode: ', Ord(Zip.Mode));

  // A deflated entry whose source fails is left out; the next entry takes its place
  S := TBytesStream.Create;
  Zip.Open(S, TZipMode.zmWrite);
  try
    Zip.Add(TFailingStream.Create, 'failing.bin');
  except
    on E: Exception do
      Show('failing source', E);
  end;
  Zip.Add(Data, 'after.bin');
  Zip.Close;
  S.Position := 0;
  Zip.Open(S, TZipMode.zmRead);
  var Back: TBytes;
  Zip.Read(0, Back);
  WriteLn('after the failure: ', Zip.FileCount, ' ', Zip.FileNames[0], ' ', Length(Back),
    ' at ', Zip.FileInfo[0].LocalHeaderOffset);
  Zip.Close;

  // Entries without bit 11: one with an ASCII name, one whose name is code page 437
  S := TBytesStream.Create;
  Zip.Open(S, TZipMode.zmWrite);
  Zip.UTF8Support := False;
  Zip.Add(Data, 'plain.txt', TZipCompression.zcStored);
  Zip.Add(Data, 'Qcp437.txt', TZipCompression.zcStored);
  Zip.Close;
  var Raw := S.Bytes;
  for var I := 0 to High(Raw) - 1 do
    if (Raw[I] = Ord('Q')) and (Raw[I + 1] = Ord('c')) then
      Raw[I] := $82;
  S := TBytesStream.Create(Raw);
  // UTF8Support stays False in the TZipFile that wrote the archive
  Zip.Free;
  Zip := TZipFile.Create;
  Zip.Open(S, TZipMode.zmReadWrite);
  Zip.FileComment[0] := #$65E5#$672C;
  try
    Zip.FileComment[1] := #$65E5#$672C;
  except
    on E: Exception do
      Show('comment on a code page 437 name', E);
  end;
  Zip.FileComment[1] := 'ascii';
  Zip.Close;
  S.Position := 0;
  Zip.Open(S, TZipMode.zmRead);
  for var I := 0 to Zip.FileCount - 1 do
    WriteLn(Zip.FileNames[I], ' flag ', Zip.FileInfo[I].Flag, ': ', Zip.FileComment[I]);
  Zip.Close;

  // More entries than the end record holds without Zip64
  Zip.MaxFileCount := 70000;
  Zip.Open(TBytesStream.Create(ManyEntries(65536)), TZipMode.zmReadWrite);
  WriteLn('many: ', Zip.FileCount);
  Zip.Comment := 'x';
  try
    Zip.Close;
  except
    on E: Exception do
      Show('Close with 65536 entries', E);
  end;
  WriteLn('mode: ', Ord(Zip.Mode));
  Zip.Free;
end.
