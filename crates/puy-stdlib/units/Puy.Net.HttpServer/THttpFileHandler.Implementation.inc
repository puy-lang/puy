// ===== The handler of static files (docs/spec/stdlib/Puy.Net.HttpServer/THttpFileHandler.md) =====

type
  // The bytes Start..Start + Length - 1 of a file, for a 206 answer.
  TFileRangeStream = class(TStream)
  private
    FSource: TStream;
    FStart: Int64;
    FLength: Int64;
    FPosition: Int64;
  protected
    function GetSize: Int64; override;
    function GetCanSeek: Boolean; override;
  public
    constructor Create(const Source: TStream; const Start, Length: Int64);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
  end;

  // A file of the file system a handler was given (THttpFileHandler.Create(FS, Root)), read
  // through its handle.
  TFileHandleStream = class(TStream)
  private
    FFile: IFileHandle;
  protected
    function GetSize: Int64; override;
    function GetCanSeek: Boolean; override;
  public
    constructor Create(const AFile: IFileHandle);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
  end;

  // What a Range field asks for (RFC 9110 14.2).
  TFileRangeKind = (frWhole, frSingle, frUnsatisfiable);

  // What LocateUnderRoot finds: the path resolves under the root, cannot be resolved, or
  // resolves to a place the handler refuses (outside the root, a name it does not serve).
  TFileLocation = (flFound, flMissing, flRefused);

  // The state the handler THttpFileHandler.Create returns keeps.
  TFileHandlerState = class(TRefObject)
  private
    // The file system given to the handler; nil for the one in use at each request
    FFileSystem: IFileSystem;
    FRoot: string;
    FOptions: THttpFileHandlerOptions;
    procedure AddCommonHeaders(const Response: THttpServerResponse);
    function ServeFile(
      const Request: THttpServerRequest;
      const FS: IFileSystem;
      const Path: string;
      const Info: TFileSystemInfo
    ): THttpServerResponse;
    function ServeListing(
      const FS: IFileSystem;
      const Directory: string;
      const Parts: TArray<string>
    ): THttpServerResponse;
    function ServeIndexOf(
      const Request: THttpServerRequest;
      const FS: IFileSystem;
      const Root, Directory: string
    ): THttpServerResponse;
    function AnswerMissing(
      const Request: THttpServerRequest;
      const FS: IFileSystem;
      const Root: string;
      const Parts: TArray<string>;
      const Kind: THttpFileMissingKind
    ): THttpServerResponse;
  public
    constructor Create(
      const FileSystem: IFileSystem;
      const Root: string;
      const Options: THttpFileHandlerOptions
    );
    function Handle(const Request: THttpServerRequest): THttpServerResponse;
  end;

{ TFileRangeStream }

constructor TFileRangeStream.Create(const Source: TStream; const Start, Length: Int64);
begin
  inherited Create;
  FSource := Source;
  FStart := Start;
  FLength := Length;
end;

function TFileRangeStream.GetSize: Int64;
begin
  Result := FLength;
end;

function TFileRangeStream.GetCanSeek: Boolean;
begin
  Result := True;
end;

function TFileRangeStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  if (Count <= 0) or (FPosition >= FLength) then
    Exit(0);
  var Wanted := Integer(Min(Int64(Count), FLength - FPosition));
  FSource.Position := FStart + FPosition;
  Result := FSource.Read(Buffer, Offset, Wanted);
  Inc(FPosition, Result);
end;

function TFileRangeStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the stream is read-only');
end;

function TFileRangeStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  var Target: Int64;
  case Origin of
    TSeekOrigin.soBeginning: Target := Offset;
    TSeekOrigin.soCurrent: Target := FPosition + Offset;
  else
    Target := FLength + Offset;
  end;
  if Target < 0 then
    raise EStreamError.Create(
      'cannot seek to ' + IntToStr(Target) + ', before the start of the stream'
    );
  FPosition := Target;
  Result := Target;
end;

procedure TFileRangeStream.Close;
begin
  FSource.Close;
  inherited Close;
end;

{ TFileHandleStream }

constructor TFileHandleStream.Create(const AFile: IFileHandle);
begin
  inherited Create;
  FFile := AFile;
end;

function TFileHandleStream.GetSize: Int64;
begin
  Result := FFile.GetSize;
end;

function TFileHandleStream.GetCanSeek: Boolean;
begin
  Result := True;
end;

function TFileHandleStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  if Count <= 0 then
    Exit(0);
  var Bytes := FFile.Read(Count);
  Result := Length(Bytes);
  if Result > 0 then
    BytesCopy(Buffer, Offset, Bytes, 0, Result);
end;

function TFileHandleStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the stream is read-only');
end;

function TFileHandleStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  case Origin of
    TSeekOrigin.soBeginning: Result := FFile.Seek(Offset, TFileSeekOrigin.fsoBeginning);
    TSeekOrigin.soCurrent: Result := FFile.Seek(Offset, TFileSeekOrigin.fsoCurrent);
  else
    Result := FFile.Seek(Offset, TFileSeekOrigin.fsoEnd);
  end;
end;

procedure TFileHandleStream.Close;
begin
  FFile.Close;
  inherited Close;
end;

{ Names and paths }

// Whether Name is one of the names of devices on Windows (CON, NUL, COM1, ...), with or
// without an extension. Checked on every OS so that a URL means the same everywhere.
function IsWindowsDeviceName(const Name: string): Boolean;
const
  Devices: array[0..5] of string = ('CON', 'PRN', 'AUX', 'NUL', 'CONIN$', 'CONOUT$');
begin
  var Stem := Name;
  var Dot := Pos('.', Stem);
  if Dot > 0 then
    Stem := Copy(Stem, 1, Dot - 1);
  Stem := UpperCase(TrimRight(Stem));
  for var Device in Devices do
    if Stem = Device then
      Exit(True);
  if (Length(Stem) = 4) and ((Copy(Stem, 1, 3) = 'COM') or (Copy(Stem, 1, 3) = 'LPT')) then
  begin
    var Last := Stem[4];
    Exit(((Last >= '0') and (Last <= '9')) or (Last = #$B9) or (Last = #$B2) or (Last = #$B3));
  end;
  Result := False;
end;

// Whether the handler serves an entry of this name: not hidden (a leading `.`, which also
// covers `..`), without NUL, `/`, `\` or `:`, and not a name of a device on Windows.
function IsServableName(const Name: string): Boolean;
begin
  if (Name = '') or (Name[1] = '.') then
    Exit(False);
  for var I := 1 to Length(Name) do
    if (Name[I] = #0) or (Name[I] = '/') or (Name[I] = '\') or (Name[I] = ':') then
      Exit(False);
  Result := not IsWindowsDeviceName(Name);
end;

// The parts of the decoded path of a request, without the empty ones and `.`; False if the
// path does not start with `/` or has a part the handler does not serve.
function RequestPathParts(const Path: string; out Parts: TArray<string>): Boolean;
begin
  Parts := [];
  if (Path = '') or (Path[1] <> '/') then
    Exit(False);
  for var Part in SplitString(Path, '/') do
  begin
    if (Part = '') or (Part = '.') then
      Continue;
    if not IsServableName(Part) then
      Exit(False);
    SetLength(Parts, Length(Parts) + 1);
    Parts[High(Parts)] := Part;
  end;
  Result := True;
end;

function JoinUnder(const Base: string; const Parts: TArray<string>): string;
begin
  Result := Base;
  for var Part in Parts do
    Result := IncludeTrailingPathDelimiter(Result) + Part;
end;

// Whether the real path Path is Root or inside it (both resolved by Canonicalize): Root is
// followed by a separator of the target (an installed file system may use `/` on Windows).
function IsWithinRoot(const Path, Root: string): Boolean;
begin
  if (Path = Root) or (Root = '') then
    Exit(Path = Root);
  if not StartsStr(Root, Path) then
    Exit(False);
  Result := IsPathDelimiter(Root, Length(Root)) or IsPathDelimiter(Path, Length(Root) + 1);
end;

// The file system the file functions use now: the installed one or the host's.
function FileSystemInUse: IFileSystem;
begin
  Result := TFileSystem.Installed;
  if Result = nil then
    Result := TFileSystem.Host;
end;

// Whether every part of the real path Path below Root is a name the handler serves: a short
// name on Windows (GIT~1) or a link may resolve to a hidden name or a device name.
function PartsBelowRootServable(const Path, Root: string): Boolean;
begin
  var Rest := Copy(Path, Length(Root) + 1, Length(Path));
  for var Part in SplitString(Rest, '/' + PathDelim) do
    if (Part <> '') and not IsServableName(Part) then
      Exit(False);
  Result := True;
end;

// Resolves Path, checks that it stays under Root and reads what it names (following links):
// flMissing if it cannot be resolved or read, flRefused if it leads outside Root or to a name
// not served.
function LocateUnderRoot(
  const FS: IFileSystem;
  const Root, Path: string;
  out Real: string;
  out Info: TFileSystemInfo
): TFileLocation;
begin
  Real := '';
  Info := Default(TFileSystemInfo);
  try
    Real := FS.Canonicalize(Path);
    if not IsWithinRoot(Real, Root) or not PartsBelowRootServable(Real, Root) then
      Exit(TFileLocation.flRefused);
    Info := FS.GetInfo(Real, True);
    Result := TFileLocation.flFound;
  except
    on EInOutError do
      Result := TFileLocation.flMissing;
  end;
end;

// The path of the directory with the trailing `/`, encoded, for the redirect.
function DirectoryLocation(const Parts: TArray<string>; const Query: string): string;
begin
  Result := '/';
  for var Part in Parts do
    Result := Result + TURI.URLEncode(Part) + '/';
  if Query <> '' then
    Result := Result + '?' + Query;
end;

function HtmlEscape(const S: string): string;
begin
  Result := '';
  for var I := 1 to Length(S) do
    case S[I] of
      '&': Result := Result + '&amp;';
      '<': Result := Result + '&lt;';
      '>': Result := Result + '&gt;';
      '"': Result := Result + '&quot;';
      '''': Result := Result + '&#39;';
    else
      Result := Result + S[I];
    end;
end;

// The media type of a file from its extension (letter case ignored); text types are UTF-8.
function FileContentType(const Path: string): string;
const
  Extensions: array[0..30] of string = (
    'html',
    'htm',
    'css',
    'js',
    'mjs',
    'json',
    'map',
    'wasm',
    'svg',
    'png',
    'jpg',
    'jpeg',
    'gif',
    'webp',
    'avif',
    'ico',
    'txt',
    'md',
    'csv',
    'xml',
    'pdf',
    'woff',
    'woff2',
    'ttf',
    'otf',
    'mp4',
    'webm',
    'mp3',
    'ogg',
    'wav',
    'zip'
  );
  Types: array[0..30] of string = (
    'text/html',
    'text/html',
    'text/css',
    'text/javascript',
    'text/javascript',
    'application/json',
    'application/json',
    'application/wasm',
    'image/svg+xml',
    'image/png',
    'image/jpeg',
    'image/jpeg',
    'image/gif',
    'image/webp',
    'image/avif',
    'image/x-icon',
    'text/plain',
    'text/markdown',
    'text/csv',
    'application/xml',
    'application/pdf',
    'font/woff',
    'font/woff2',
    'font/ttf',
    'font/otf',
    'video/mp4',
    'video/webm',
    'audio/mpeg',
    'audio/ogg',
    'audio/wav',
    'application/zip'
  );
begin
  var Ext := LowerCase(ExtractFileExt(Path));
  if Ext <> '' then
    Ext := Copy(Ext, 2, Length(Ext));
  for var I := Low(Extensions) to High(Extensions) do
    if Extensions[I] = Ext then
    begin
      Result := Types[I];
      if StartsStr('text/', Result) then
        Result := Result + '; charset=utf-8';
      Exit;
    end;
  Result := 'application/octet-stream';
end;

{ Conditional and range requests }

// Whether the weight of a list item of Accept-Encoding (`gzip;q=0.5`) is above 0: no `q`, or
// one whose value is not 0 (`0`, `0.`, `0.0` up to three zeros).
function CodingWeighted(const Params: string): Boolean;
begin
  for var Param in SplitString(Params, ';') do
  begin
    var Eq := Pos('=', Param);
    if (Eq = 0) or not SameText(Trim(Copy(Param, 1, Eq - 1)), 'q') then
      Continue;
    var Q := Trim(Copy(Param, Eq + 1, Length(Param)));
    if (Q = '') or (Q[1] <> '0') then
      Exit(True);
    for var I := 2 to Length(Q) do
      if (Q[I] <> '.') and (Q[I] <> '0') then
        Exit(True);
    Exit(False);
  end;
  Result := True;
end;

// Whether a request accepts gzip (RFC 9110 12.5.3): Accept-Encoding lists `gzip`, or else `*`,
// with a weight above 0.
function AcceptsGzip(const Headers: THttpHeaders): Boolean;
begin
  var Star := False;
  var StarWeighted := False;
  for var Line in Headers.Values('Accept-Encoding') do
    for var Item in SplitString(Line, ',') do
    begin
      var Coding := Trim(Item);
      var Params := '';
      var Semi := Pos(';', Coding);
      if Semi > 0 then
      begin
        Params := Copy(Coding, Semi + 1, Length(Coding));
        Coding := Trim(Copy(Coding, 1, Semi - 1));
      end;
      if SameText(Coding, 'gzip') then
        Exit(CodingWeighted(Params));
      if Coding = '*' then
      begin
        Star := True;
        StarWeighted := CodingWeighted(Params);
      end;
    end;
  Result := Star and StarWeighted;
end;

// Whether If-None-Match lists the entity tag (weak comparison, RFC 9110 8.8.3.2) or `*`.
function NoneMatchHits(const Values: TArray<string>; const ETag: string): Boolean;
begin
  var Opaque := ETag;
  if StartsStr('W/', Opaque) then
    Opaque := Copy(Opaque, 3, Length(Opaque));
  for var Line in Values do
    for var Item in SplitString(Line, ',') do
    begin
      var Tag := Trim(Item);
      if Tag = '*' then
        Exit(True);
      if StartsStr('W/', Tag) then
        Tag := Copy(Tag, 3, Length(Tag));
      if Tag = Opaque then
        Exit(True);
    end;
  Result := False;
end;

// A decimal number of bytes; a value too large for Int64 is High(Int64).
function TryParseByteCount(const S: string; out Value: Int64): Boolean;
begin
  Value := 0;
  if S = '' then
    Exit(False);
  for var I := 1 to Length(S) do
  begin
    if (S[I] < '0') or (S[I] > '9') then
      Exit(False);
    var Digit := Ord(S[I]) - Ord('0');
    if Value > (High(Int64) - Digit) div 10 then
      Value := High(Int64)
    else
      Value := Value * 10 + Digit;
  end;
  Result := True;
end;

// The range a Range field asks for in a file of Size bytes. A field the handler does not
// understand (another unit, bad syntax, several ranges) asks for the whole file.
function ParseByteRange(
  const Value: string;
  const Size: Int64;
  out First, Last: Int64
): TFileRangeKind;
begin
  First := 0;
  Last := 0;
  var Eq := Pos('=', Value);
  if (Eq = 0) or not SameText(Trim(Copy(Value, 1, Eq - 1)), 'bytes') then
    Exit(TFileRangeKind.frWhole);
  var Spec := Trim(Copy(Value, Eq + 1, Length(Value)));
  var Dash := Pos('-', Spec);
  if (Pos(',', Spec) > 0) or (Dash = 0) then
    Exit(TFileRangeKind.frWhole);
  var A := Trim(Copy(Spec, 1, Dash - 1));
  var B := Trim(Copy(Spec, Dash + 1, Length(Spec)));
  var N: Int64;
  if A = '' then
  begin
    // The last N bytes
    if not TryParseByteCount(B, N) then
      Exit(TFileRangeKind.frWhole);
    if (N = 0) or (Size = 0) then
      Exit(TFileRangeKind.frUnsatisfiable);
    First := Max(Int64(0), Size - N);
    Last := Size - 1;
    Exit(TFileRangeKind.frSingle);
  end;
  if not TryParseByteCount(A, First) then
    Exit(TFileRangeKind.frWhole);
  Last := High(Int64);
  if (B <> '') and not TryParseByteCount(B, Last) then
    Exit(TFileRangeKind.frWhole);
  if Last < First then
    Exit(TFileRangeKind.frWhole);
  if First >= Size then
    Exit(TFileRangeKind.frUnsatisfiable);
  Last := Min(Last, Size - 1);
  Result := TFileRangeKind.frSingle;
end;

{ TFileHandlerState }

function NotFound: THttpServerResponse;
begin
  Result := THttpServerResponse.Text('Not Found', THttpStatus.NotFound);
end;

procedure TFileHandlerState.AddCommonHeaders(const Response: THttpServerResponse);
begin
  Response.Headers.SetValue('X-Content-Type-Options', 'nosniff');
  if FOptions.CacheControl <> '' then
    Response.Headers.SetValue('Cache-Control', FOptions.CacheControl);
end;

constructor TFileHandlerState.Create(
  const FileSystem: IFileSystem;
  const Root: string;
  const Options: THttpFileHandlerOptions
);
begin
  inherited Create;
  FFileSystem := FileSystem;
  FRoot := Root;
  FOptions := Options;
end;

function TFileHandlerState.Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Method := Request.Method;
  if (Method <> 'GET') and (Method <> 'HEAD') then
    Exit(
      THttpServerResponse.Text('Method Not Allowed', THttpStatus.MethodNotAllowed).WithHeader(
        'Allow',
        'GET, HEAD'
      )
    );
  var Parts: TArray<string>;
  if not RequestPathParts(Request.Path, Parts) then
    Exit(NotFound);
  var FS := FFileSystem;
  if FS = nil then
    FS := FileSystemInUse;
  var Root: string;
  try
    Root := FS.Canonicalize(FRoot);
  except
    on EInOutError do
      Exit(NotFound);
  end;
  var Real: string;
  var Info: TFileSystemInfo;
  case LocateUnderRoot(FS, Root, JoinUnder(Root, Parts), Real, Info) of
    TFileLocation.flMissing:
      Exit(AnswerMissing(Request, FS, Root, Parts, THttpFileMissingKind.mkNotFound));
    TFileLocation.flRefused:
      Exit(NotFound);
  end;
  var Slash := EndsStr('/', Request.Path);
  if Info.Kind = TFileKind.fkDirectory then
  begin
    if not Slash then
      Exit(
        THttpServerResponse.Redirect(
          DirectoryLocation(Parts, Request.Query),
          THttpStatus.MovedPermanently
        )
      );
    if FOptions.IndexFile <> '' then
    begin
      Result := ServeIndexOf(Request, FS, Root, Real);
      if Result <> nil then
        Exit;
    end;
    if FOptions.Listing then
      Exit(ServeListing(FS, Real, Parts));
    Exit(AnswerMissing(Request, FS, Root, Parts, THttpFileMissingKind.mkNoIndex));
  end;
  if (Info.Kind <> TFileKind.fkFile) or Slash then
    Exit(NotFound);
  Result := ServeFile(Request, FS, Real, Info);
end;

function TFileHandlerState.ServeFile(
  const Request: THttpServerRequest;
  const FS: IFileSystem;
  const Path: string;
  const Info: TFileSystemInfo
): THttpServerResponse;
begin
  var Stream: TStream;
  var Headers := Request.Headers;
  // A file of Puy.Resources embedded in the program has its SHA-256 and no time: a strong
  // entity tag (docs/spec/stdlib/Puy.Net.HttpServer/THttpFileHandler.md). One kept only as
  // gzip goes as its gzip bytes to a request that accepts gzip, decompressed to the others.
  var Digest := '';
  var Gzip := False;
  var Vary := False;
  try
    if FFileSystem = nil then
      Stream := TFile.OpenRead(Path)
    else if (FFileSystem as TObject) is TResourceFileSystem then
    begin
      var Resources := TResourceFileSystem(FFileSystem as TObject);
      var Entry := Resources.Entry(Path);
      Digest := Entry.Digest;
      Vary := Entry.Encoding = TResourceEncoding.reGzip;
      Gzip := Vary and AcceptsGzip(Headers);
      if Gzip then
      begin
        Digest := Entry.StoredDigest;
        Stream := TFileHandleStream.Create(Resources.OpenStored(Path));
      end
      else
        Stream := TFileHandleStream.Create(Resources.OpenFile(Path, TFileOpenMode.omRead));
    end
    else
      Stream := TFileHandleStream.Create(FS.OpenFile(Path, TFileOpenMode.omRead));
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        Exit(NotFound)
      else
        raise;
  end;
  var Size := Stream.Size;
  var ETag := '';
  var Modified: Int64 := 0;
  if Digest <> '' then
    ETag := '"' + Digest + '"'
  else if Info.HasModified then
    ETag := 'W/"' + LowerCase(IntToHex(Size, 1)) + '-' + LowerCase(IntToHex(Info.Modified, 1)) +
        '"';
  if Info.HasModified then
    Modified := TInstant.FromUnixNanos(Info.Modified).ToUnixSeconds;
  // RFC 9110 13.2.2: If-None-Match, else If-Modified-Since, then Range
  var Unchanged := False;
  var Since: Int64;
  if (ETag <> '') and Headers.Contains('If-None-Match') then
    Unchanged := NoneMatchHits(Headers.Values('If-None-Match'), ETag)
  else if Info.HasModified and (Length(Headers.Values('If-Modified-Since')) = 1) and
      TryParseHttpDate(Headers.Value('If-Modified-Since'), Since) then
    Unchanged := Modified <= Since;
  var ContentType := FileContentType(Path);
  if Unchanged then
    Result := THttpServerResponse.Stream(Stream, '', THttpStatus.NotModified)
  else
  begin
    Result := nil;
    var Ranges := Headers.Values('Range');
    var Applies := (Request.Method = 'GET') and (Length(Ranges) = 1);
    if Applies and Headers.Contains('If-Range') then
    begin
      // A strong entity tag matches itself; a weak one never does, so only a date can match
      // then (RFC 9110 13.1.5)
      var Ranged := Length(Headers.Values('If-Range')) = 1;
      if Ranged and (Digest <> '') then
        Applies := Trim(Headers.Value('If-Range')) = ETag
      else
        Applies := Ranged and Info.HasModified and
            TryParseHttpDate(Headers.Value('If-Range'), Since) and (Since = Modified);
    end;
    if Applies then
    begin
      var First: Int64;
      var Last: Int64;
      case ParseByteRange(Ranges[0], Size, First, Last) of
        TFileRangeKind.frSingle:
          Result := THttpServerResponse.Stream(
            TFileRangeStream.Create(
              Stream,
              First,
              Last - First + 1
            ),
            ContentType,
            THttpStatus.PartialContent
          ).WithHeader(
            'Content-Range',
            'bytes ' + IntToStr(First) + '-' + IntToStr(Last) + '/' +
                IntToStr(Size)
          );
        TFileRangeKind.frUnsatisfiable:
        begin
          Stream.Close;
          Result := THttpServerResponse.Text(
            'Range Not Satisfiable',
            THttpStatus.RangeNotSatisfiable
          ).WithHeader('Content-Range', 'bytes */' + IntToStr(Size));
          if Vary then
            Result.Headers.SetValue('Vary', 'Accept-Encoding');
          Exit;
        end;
      end;
    end;
    if Result = nil then
      Result := THttpServerResponse.Stream(Stream, ContentType);
    if Gzip then
      Result.Headers.SetValue('Content-Encoding', 'gzip');
  end;
  if Vary then
    Result.Headers.SetValue('Vary', 'Accept-Encoding');
  if Info.HasModified then
    Result.Headers.SetValue('Last-Modified', HttpDateOf(TInstant.FromUnixNanos(Info.Modified)));
  if ETag <> '' then
    Result.Headers.SetValue('ETag', ETag);
  Result.Headers.SetValue('Accept-Ranges', 'bytes');
  AddCommonHeaders(Result);
end;

// The index file of the real directory Directory when it is a file under Root the handler
// serves; nil otherwise.
function TFileHandlerState.ServeIndexOf(
  const Request: THttpServerRequest;
  const FS: IFileSystem;
  const Root, Directory: string
): THttpServerResponse;
begin
  Result := nil;
  var Index: string;
  var Info: TFileSystemInfo;
  if (LocateUnderRoot(FS, Root, JoinUnder(Directory, [FOptions.IndexFile]), Index, Info) =
      TFileLocation.flFound) and (Info.Kind = TFileKind.fkFile) then
    Result := ServeFile(Request, FS, Index, Info);
end;

// The answer to a path that cannot be resolved (mkNotFound) or to a directory with nothing to
// serve (mkNoIndex): OnMissing, then the index of the root for a missing path whose last part
// has no `.` when ServeIndexForMissing is on, then 404.
function TFileHandlerState.AnswerMissing(
  const Request: THttpServerRequest;
  const FS: IFileSystem;
  const Root: string;
  const Parts: TArray<string>;
  const Kind: THttpFileMissingKind
): THttpServerResponse;
begin
  if Assigned(FOptions.OnMissing) then
  begin
    var Missing := Default(THttpFileMissing);
    Missing.Request := Request;
    Missing.FileSystem := FS;
    Missing.Root := Root;
    Missing.Path := string.Join('/', Parts);
    Missing.Kind := Kind;
    Result := FOptions.OnMissing(Missing);
    if Result <> nil then
      Exit;
  end;
  if FOptions.ServeIndexForMissing and (Kind = THttpFileMissingKind.mkNotFound) and
      (Length(Parts) > 0) and (Pos('.', Parts[High(Parts)]) = 0) then
  begin
    Result := ServeIndexOf(Request, FS, Root, Root);
    if Result <> nil then
      Exit;
  end;
  Result := NotFound;
end;

function TFileHandlerState.ServeListing(
  const FS: IFileSystem;
  const Directory: string;
  const Parts: TArray<string>
): THttpServerResponse;
begin
  var Directories: TArray<string> := [];
  var Files: TArray<string> := [];
  for var Entry in FS.ListDirectory(Directory) do
  begin
    if not IsServableName(Entry.Name) then
      Continue;
    var Kind := Entry.Kind;
    if Kind = TFileKind.fkSymLink then
      try
        Kind := FS.GetInfo(JoinUnder(Directory, [Entry.Name]), True).Kind;
      except
        on EInOutError do
          Continue;
      end;
    if Kind = TFileKind.fkDirectory then
    begin
      SetLength(Directories, Length(Directories) + 1);
      Directories[High(Directories)] := Entry.Name;
    end
    else if Kind = TFileKind.fkFile then
    begin
      SetLength(Files, Length(Files) + 1);
      Files[High(Files)] := Entry.Name;
    end;
  end;
  TArray.Sort<string>(Directories);
  TArray.Sort<string>(Files);
  var Title: string := '/';
  for var Part in Parts do
    Title := Title + Part + '/';
  Title := 'Index of ' + HtmlEscape(Title);
  var Html := '<!DOCTYPE html>'#10'<html>'#10'<head>'#10'<meta charset="utf-8">'#10 +
      '<title>' + Title + '</title>'#10'</head>'#10'<body>'#10'<h1>' + Title + '</h1>'#10'<ul>'#10;
  if Length(Parts) > 0 then
    Html := Html + '<li><a href="../">../</a></li>'#10;
  for var Name in Directories do
    Html := Html + '<li><a href="' + TURI.URLEncode(Name) + '/">' + HtmlEscape(Name) +
        '/</a></li>'#10;
  for var Name in Files do
    Html := Html + '<li><a href="' + TURI.URLEncode(Name) + '">' + HtmlEscape(Name) +
        '</a></li>'#10;
  Html := Html + '</ul>'#10'</body>'#10'</html>'#10;
  Result := THttpServerResponse.Html(Html);
  AddCommonHeaders(Result);
end;

{ THttpFileHandlerOptions }

// Default inside the record names THttpFileHandlerOptions.Default.
function ZeroFileHandlerOptions: THttpFileHandlerOptions;
begin
  Result := Default(THttpFileHandlerOptions);
end;

class function THttpFileHandlerOptions.Default: THttpFileHandlerOptions;
begin
  Result := ZeroFileHandlerOptions;
  Result.Listing := False;
  Result.IndexFile := 'index.html';
  Result.CacheControl := '';
  Result.ServeIndexForMissing := False;
  Result.OnMissing := nil;
end;

{ THttpFileHandler }

class function THttpFileHandler.Create(const Root: string): THttpHandler;
begin
  Result := Create(Root, THttpFileHandlerOptions.Default);
end;

class function THttpFileHandler.Create(
  const Root: string;
  const Options: THttpFileHandlerOptions
): THttpHandler;
begin
  Result := CreateOn(nil, Root, Options);
end;

class function THttpFileHandler.Create(const FS: IFileSystem; const Root: string): THttpHandler;
begin
  Result := Create(FS, Root, THttpFileHandlerOptions.Default);
end;

class function THttpFileHandler.Create(
  const FS: IFileSystem;
  const Root: string;
  const Options: THttpFileHandlerOptions
): THttpHandler;
begin
  if FS = nil then
    raise EArgumentException.Create('THttpFileHandler.Create: the file system is nil');
  Result := CreateOn(FS, Root, Options);
end;

class function THttpFileHandler.CreateOn(
  const FS: IFileSystem;
  const Root: string;
  const Options: THttpFileHandlerOptions
): THttpHandler;
begin
  if Root = '' then
    raise EArgumentException.Create('THttpFileHandler.Create: the root is empty');
  if (Options.IndexFile <> '') and not IsServableName(Options.IndexFile) then
    raise EArgumentException.Create(
      'THttpFileHandlerOptions.IndexFile is not a name the handler serves: ' +
          Options.IndexFile
    );
  if Options.ServeIndexForMissing and (Options.IndexFile = '') then
    raise EArgumentException.Create(
      'THttpFileHandlerOptions.ServeIndexForMissing needs an IndexFile'
    );
  if Options.CacheControl <> '' then
    // The same checks as a field of a response
    THttpHeaders.Create.SetValue('Cache-Control', Options.CacheControl);
  var State := TFileHandlerState.Create(FS, Root, Options);
  Result :=
      function(const Request: THttpServerRequest): THttpServerResponse
      begin
        Result := State.Handle(Request);
      end;
end;
