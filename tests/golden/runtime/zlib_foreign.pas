program ZLibForeign;

// Independent Python vectors cover stored, fixed and dynamic blocks plus gzip members.
uses
  System.Classes, System.SysUtils, System.ZLib;

type
  TByteSource = class(TBytesStream)
  protected
    function GetCanSeek: Boolean; override;
  public
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function TByteSource.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TByteSource.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  // Split headers, code tables, and trailer fields at every byte.
  if Count > 1 then
    Count := 1;
  Result := inherited Read(Buffer, Offset, Count);
end;

function Decode(const Data: TBytes; Bits: Integer): string;
begin
  var Source := TByteSource.Create(Data);
  var Decoder := TZDecompressionStream.Create(Source, Bits);
  var Output := TMemoryStream.Create;
  var Chunk: TBytes;
  SetLength(Chunk, 301);
  while True do
  begin
    var N := Decoder.Read(Chunk, Length(Chunk));
    if N = 0 then
      Break;
    Output.WriteBuffer(Chunk, N);
  end;
  Result := TEncoding.UTF8.GetString(Output.ToBytes);
end;

begin
  // python3: import zlib; zlib.compress(b'abcde' * 10000).hex()
  var DynamicData: TBytes := [
    $78, $9C, $ED, $C4, $49, $11, $00, $00, $08, $04, $A0, $AC, $EB, $D1,
    $BF, $82, $3D, $1C, $78, $90, $EA, $D9, $48, $92, $24, $49, $92, $24,
    $49, $92, $24, $49, $92, $24, $49, $92, $24, $49, $92, $24, $49, $92,
    $24, $49, $92, $24, $49, $92, $24, $49, $92, $24, $49, $92, $24, $49,
    $92, $24, $49, $92, $24, $49, $92, $24, $49, $92, $24, $49, $92, $24,
    $49, $92, $24, $49, $92, $24, $49, $92, $24, $49, $92, $24, $49, $92,
    $24, $49, $92, $24, $49, $92, $24, $49, $92, $24, $E9, $4B, $07, $72,
    $C0, $8C, $56
  ];
  // python3: import zlib; c = zlib.compressobj(wbits=-15, strategy=zlib.Z_FIXED);
  // (c.compress(b'Fixed Huffman!') + c.flush()).hex()
  var FixedData: TBytes := [
    $73, $CB, $AC, $48, $4D, $51, $F0, $28, $4D, $4B, $CB, $4D, $CC, $53,
    $04, $00
  ];
  // python3: import zlib; zlib.compress(b'stored block', level=0).hex()
  var StoredData: TBytes := [
    $78, $01, $01, $0C, $00, $F3, $FF, $73, $74, $6F, $72, $65, $64, $20,
    $62, $6C, $6F, $63, $6B, $1F, $80, $04, $BD
  ];
  // python3: import gzip, struct, zlib; a = gzip.compress(b'first-', mtime=0);
  // h = a[:3] + b'\x1e' + a[4:10] + b'\x05\x00XY\x01\x00!name\x00comment\x00';
  // (h + struct.pack('<H', zlib.crc32(h) & 0xffff) + a[10:] + gzip.compress(b'second', mtime=0)).hex()
  var GzipData: TBytes := [
    $1F, $8B, $08, $1E, $00, $00, $00, $00, $02, $03, $05, $00, $58, $59,
    $01, $00, $21, $6E, $61, $6D, $65, $00, $63, $6F, $6D, $6D, $65, $6E,
    $74, $00, $3A, $4C, $4B, $CB, $2C, $2A, $2E, $D1, $05, $00, $41, $06,
    $40, $62, $06, $00, $00, $00, $1F, $8B, $08, $00, $00, $00, $00, $00,
    $02, $03, $2B, $4E, $4D, $CE, $CF, $4B, $01, $00, $69, $11, $1F, $B6,
    $06, $00, $00, $00
  ];

  var DynamicText := Decode(DynamicData, 15);
  Assert(Length(DynamicText) = 50000, 'dynamic block length');
  var Pattern := 'abcde';
  for var I := 1 to Length(DynamicText) do
    Assert(DynamicText[I] = Pattern[(I - 1) mod 5 + 1], 'dynamic block contents');
  WriteLn('dynamic: ', Length(DynamicText));
  WriteLn(Decode(FixedData, -15));
  WriteLn(Decode(StoredData, 15));
  WriteLn(Decode(GzipData, 31));

  var PackedData := ZCompressStr('skip and read');
  var Source := TMemoryStream.Create;
  Source.WriteBuffer(PackedData, Length(PackedData));
  Source.WriteData(Byte(27));
  Source.Position := 0;
  var Decoder := TZDecompressionStream.Create(Source);
  WriteLn(Decoder.Seek(5, TSeekOrigin.soBeginning), ' ', Decoder.Position);
  var Remaining: TBytes;
  SetLength(Remaining, 12);
  Assert(Decoder.Read(Remaining, 1, 10) = 8, 'forward seek and short read at EOF');
  WriteLn(TEncoding.UTF8.GetString(Remaining, 1, 8));
  WriteLn(Decoder.Seek(100, TSeekOrigin.soCurrent));
  Decoder.Close;
  var Trailing: Byte := 0;
  Source.ReadBufferData(Trailing);
  WriteLn(Trailing);
end.
