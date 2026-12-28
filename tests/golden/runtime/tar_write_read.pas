// puy-test: clock=1781000000000000000
program TarWriteRead;

// TTarWriter and TTarReader on streams in memory (spec/stdlib/Puy.Tar/README.md 2, 3): what is
// written is read back with every field, the content is a stream valid until Next, names that
// do not fit into a header go to an extended one, and an archive is copied entry by entry.
uses
  Puy.Tar,
  System.Classes,
  System.SysUtils,
  System.ZLib;

function Text(const Stream: TStream): string;
begin
  var Sink := TBytesStream.Create;
  Sink.CopyFrom(Stream);
  Result := TEncoding.UTF8.GetString(Copy(Sink.Bytes, 0, Integer(Sink.Size)));
end;

function KindName(Kind: TTarEntryKind): string;
const
  Names: array[TTarEntryKind] of string = (
    'file',
    'directory',
    'symlink',
    'hardlink',
    'char',
    'block',
    'fifo',
    'other'
  );
begin
  Result := Names[Kind];
end;

function ModeText(const Permissions: TFilePermissions): string;
begin
  Result := '';
  for var P := High(TFilePermission) downto Low(TFilePermission) do
    if P in Permissions then
      Result := Result + '1'
    else
      Result := Result + '0';
end;

// A long name is shown by its length
function Short(const Name: string): string;
begin
  Result := Name;
  if Length(Name) > 40 then
    Result := Copy(Name, 1, 8) + '...' + Length(Name).ToString;
end;

procedure Show(Source: TStream);
begin
  var R := TTarReader.Create(Source);
  while R.Next do
  begin
    var E := R.Entry;
    Write(KindName(E.Kind), ' "', Short(E.Name), '" ', ModeText(E.Permissions), ' ');
    Write(E.UserId, ':', E.GroupId, ' [', E.UserName, ':', E.GroupName, '] ');
    Write(E.Modified.ToString);
    if E.LinkTarget <> '' then
      Write(' -> "', Short(E.LinkTarget), '"');
    if E.Kind in [TTarEntryKind.CharDevice, TTarEntryKind.BlockDevice] then
      Write(' ', E.DeviceMajor, ',', E.DeviceMinor);
    WriteLn(' ', E.Size, ' "', Text(R.Content), '"');
  end;
  WriteLn('again: ', R.Next);
end;

function EntryOf(Kind: TTarEntryKind; const Name: string): TTarEntry;
begin
  Result := Default(TTarEntry);
  Result.Kind := Kind;
  Result.Name := Name;
  Result.Permissions := [TFilePermission.fpOwnerRead, TFilePermission.fpSetUserId];
  Result.Modified := TInstant.FromUnixSeconds(1000000000);
end;

begin
  var S := TBytesStream.Create;
  var W := TTarWriter.Create(S);
  var E := EntryOf(TTarEntryKind.RegularFile, 'a.txt');
  E.Size := 5;
  E.UserId := 1000;
  E.GroupId := 100;
  E.UserName := 'me';
  E.GroupName := 'us';
  // Only Size bytes are taken
  W.AddEntry(E, TStringStream.Create('hello, world'));
  W.AddEntry(EntryOf(TTarEntryKind.RegularFile, 'empty'));
  W.AddEntry(EntryOf(TTarEntryKind.Directory, 'dir'));
  E := EntryOf(TTarEntryKind.SymLink, 'dir/link');
  E.LinkTarget := '../a.txt';
  W.AddEntry(E);
  E := EntryOf(TTarEntryKind.HardLink, 'same');
  E.LinkTarget := 'a.txt';
  W.AddEntry(E);
  E := EntryOf(TTarEntryKind.CharDevice, 'null');
  E.DeviceMajor := 1;
  E.DeviceMinor := 3;
  W.AddEntry(E);
  W.AddEntry(EntryOf(TTarEntryKind.Fifo, 'pipe'));

  // Too long for the name but not with the prefix, too long for both, not ASCII, and numbers
  // and a time that do not fit
  W.AddEntry(EntryOf(TTarEntryKind.RegularFile, StringOfChar('p', 90) + '/' + 'q.txt'));
  W.AddEntry(
    EntryOf(TTarEntryKind.RegularFile, StringOfChar('p', 90) + '/' + StringOfChar('q', 90))
  );
  W.AddEntry(EntryOf(TTarEntryKind.Directory, StringOfChar('d', 300)));
  E := EntryOf(TTarEntryKind.SymLink, '日本語');
  E.LinkTarget := StringOfChar('t', 200);
  E.UserId := 4000000000;
  E.GroupId := 2097152;
  E.UserName := 'ユーザー';
  E.Modified := TInstant.FromUnixMillis(-1500);
  W.AddEntry(E);
  W.Close;
  W.Close;
  WriteLn('blocks: ', S.Size div 512, ' rest ', S.Size mod 512);
  S.Position := 0;
  Show(S);

  // Add gives a file 644 and the time of the clock
  var S2 := TBytesStream.Create;
  var W2 := TTarWriter.Create(S2);
  W2.Add(TEncoding.UTF8.GetBytes('bytes'), 'b');
  var Rest := TStringStream.Create('skip rest');
  Rest.Position := 5;
  W2.Add(Rest, 'r');
  W2.Close;
  S2.Position := 0;
  Show(S2);

  // Copied through gzip, leaving out what is not a file; the content is read in parts
  S.Position := 0;
  var Zipped := TBytesStream.Create;
  var Gzip := TZCompressionStream.Create(Zipped, TZCompressionLevel.zcDefault, 31);
  var Copier := TTarWriter.Create(Gzip);
  var R := TTarReader.Create(S);
  while R.Next do
    if R.Entry.Kind = TTarEntryKind.RegularFile then
      Copier.AddEntry(R.Entry, R.Content);
  Copier.Close;
  Gzip.Close;
  Zipped.Position := 0;
  Show(TZDecompressionStream.Create(Zipped, 31));

  // The content goes forward only, and ends with the entry
  S.Position := 0;
  R := TTarReader.Create(S);
  R.Next;
  var Content := R.Content;
  WriteLn('CanSeek ', Content.CanSeek, ', at ', Content.Seek(3, TSeekOrigin.soBeginning));
  WriteLn(Text(Content), ', at ', Content.Position);
  try
    Content.Seek(0, TSeekOrigin.soBeginning);
  except
    on X: EStreamError do
      WriteLn(X.Message);
  end;
  R.Next;
  try
    Text(Content);
  except
    on X: ETarError do
      WriteLn(X.Message);
  end;
end.
