program TarReadFormats;

// What other programs write (spec/stdlib/Puy.Tar/README.md 4): the long names of GNU, the
// prefix of ustar, the records of pax with their priority, the numbers in base 256, headers
// without a magic, names that are not UTF-8 and types that are not known. The archives are made
// here byte by byte.
uses
  Puy.Tar,
  System.Classes,
  System.SysUtils;

type
  // A header, with what a case changes in it
  THeader = record
    Bytes: TBytes;
    procedure Put(Offset: Integer; const S: string);
    function Finish: TBytes;
  end;

procedure THeader.Put(Offset: Integer; const S: string);
begin
  var B := TEncoding.UTF8.GetBytes(S);
  for var I := 0 to High(B) do
    Bytes[Offset + I] := B[I];
end;

function THeader.Finish: TBytes;
begin
  Put(148, '        ');
  var Sum := 0;
  for var B in Bytes do
    Inc(Sum, B);
  var Digits := '';
  for var I := 1 to 6 do
  begin
    Digits := Chr(Ord('0') + (Sum and 7)) + Digits;
    Sum := Sum shr 3;
  end;
  Put(148, Digits + #0' ');
  Result := Bytes;
end;

function Header(const Name: string; TypeFlag: Char; Size: Integer): THeader;
begin
  Result := Default(THeader);
  SetLength(Result.Bytes, 512);
  Result.Put(0, Name);
  Result.Put(100, '0000644'#0'0000001'#0'0000002'#0);
  var Digits := '';
  for var I := 1 to 11 do
  begin
    Digits := Chr(Ord('0') + (Size and 7)) + Digits;
    Size := Size shr 3;
  end;
  Result.Put(124, Digits + #0'00000000017'#0);
  Result.Put(156, TypeFlag);
  Result.Put(257, 'ustar'#0'00');
end;

function Padded(const Data: TBytes): TBytes;
begin
  Result := Data;
  SetLength(Result, (Length(Data) + 511) div 512 * 512);
end;

function Bytes(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

function Meta(TypeFlag: Char; const Data: TBytes): TBytes;
begin
  Result := Header('meta', TypeFlag, Length(Data)).Finish + Padded(Data);
end;

procedure Show(const Title: string; const Archive: TBytes);
begin
  WriteLn(Title);
  var R := TTarReader.Create(TBytesStream.Create(Archive));
  try
    while R.Next do
    begin
      var E := R.Entry;
      Write('  ', Ord(E.Kind), ' ', Length(E.Name), ' "', Copy(E.Name, 1, 20), '"');
      if E.LinkTarget <> '' then
        Write(' -> ', Length(E.LinkTarget), ' "', Copy(E.LinkTarget, 1, 20), '"');
      Write(' size ', E.Size, ' ', E.UserId, ':', E.GroupId, ' ', E.UserName);
      Write(' ', E.Modified.ToString);
      if E.IsLossy then
        Write(' lossy, bytes ', Length(E.NameBytes));
      WriteLn;
    end;
  except
    on X: ETarError do
      WriteLn('  ', X.Message);
  end;
end;

begin
  var Zeros: TBytes;
  SetLength(Zeros, 1024);
  var Plain := Header('plain', '0', 0).Finish;
  var LongName := StringOfChar('n', 150);

  Show(
    'GNU long name and link',
    Meta('L', Bytes(LongName + #0)) +
        Meta('K', Bytes(LongName + 'x'#0)) + Header('short', '2', 0).Finish + Plain + Zeros
  );

  var H := Header('name', '0', 0);
  H.Put(345, 'some/prefix');
  var Gnu := Header('name', '0', 0);
  Gnu.Put(257, 'ustar  '#0);
  // Times are here in the format of GNU
  Gnu.Put(345, '00000000017'#0);
  Show('prefix of ustar, not of GNU', H.Finish + Gnu.Finish + Zeros);

  // An x record is for one entry and wins; a g record is for all after it; an empty value takes
  // it back
  Show(
    'pax records',
    Meta('g', Bytes('12 uname=me'#10'8 uid=7'#10)) + Plain +
        Meta('x', Bytes('14 path=ab/cd'#10'8 uid=8'#10'16 mtime=1.2345'#10'10 a=b=cd'#10)) +
        Meta('L', Bytes('long'#0)) + Plain + Meta('x', Bytes('9 uname='#10)) + Plain + Zeros
  );
  // Of the two, the one written later
  Show(
    'pax g after x',
    Meta('x', Bytes('8 uid=8'#10'12 uname=me'#10)) + Meta('g', Bytes('8 uid=7'#10)) + Plain +
        Plain
  );
  Show(
    'pax times',
    Meta('x', Bytes('15 mtime=-1.25'#10)) + Plain +
        Meta('x', Bytes('25 mtime=99999999999.123'#10)) + Plain +
        Meta('x', Bytes('28 mtime=1.1234567891234567'#10)) + Plain
  );
  Show(
    'pax size',
    Meta('x', Bytes('9 size=3'#10)) + Plain + Padded(Bytes('abc')) + Plain + Zeros
  );

  // 2^33 as a user, and a time before 1970
  H := Header('big', '0', 0);
  for var I := 108 to 115 do
    H.Bytes[I] := 0;
  H.Bytes[108] := $80;
  H.Bytes[111] := 2;
  for var I := 136 to 147 do
    H.Bytes[I] := $FF;
  Show('base 256', H.Finish + Zeros);

  // Before ustar: no magic, a type of NUL, and a directory by its name
  H := Header('old/', #0, 0);
  H.Put(257, #0#0#0#0#0#0#0#0);
  var H2 := Header('old/file', #0, 0);
  H2.Put(257, #0#0#0#0#0#0#0#0);
  Show('v7', H.Finish + H2.Finish + Zeros);

  H := Header('x_y', '0', 0);
  H.Bytes[1] := $FF;
  Show('not UTF-8', H.Finish + Zeros);

  // The size of a link has no content after it; a type that is not known does
  Show(
    'content by type',
    Header('link', '1', 700).Finish + Header('multi', 'M', 3).Finish + Padded(Bytes('abc')) +
        Header('contiguous', '7', 3).Finish + Padded(Bytes('abc')) + Plain + Zeros
  );
  // A signed sum, as some old programs wrote: 256 less for the byte above 127
  H := Header('x_y', '0', 0);
  H.Bytes[1] := $C3;
  H.Bytes[2] := $A9;
  var Signed := H.Finish;
  var Sum := 0;
  for var I := 0 to 511 do
    if (I >= 148) and (I < 156) then
      Inc(Sum, 32)
    else if Signed[I] > 127 then
      Inc(Sum, Signed[I] - 256)
    else
      Inc(Sum, Signed[I]);
  for var I := 153 downto 148 do
  begin
    Signed[I] := Byte(Ord('0') + (Sum and 7));
    Sum := Sum shr 3;
  end;
  Show('signed checksum', Signed + Zeros);
  Show('no end mark', Plain);
  Show('nothing', nil);
end.
