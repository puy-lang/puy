program TStringsLoadUnseekable;

// Load from the current position without seeking, even across split BOMs.
// A read error must leave the previous lines intact.

uses
  System.SysUtils, System.Classes, System.ZLib;

type
  // Gives one byte of Text at a time and fails at a '!'
  TOneWay = class(TStream)
  private
    FText: string;
    FPos: Integer;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(const Text: string);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

constructor TOneWay.Create(const Text: string);
begin
  inherited Create;
  FText := Text;
end;

function TOneWay.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TOneWay.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if (Count = 0) or (FPos = Length(FText)) then
    Exit(0);
  Inc(FPos);
  if FText[FPos] = '!' then
    raise EReadError.Create('the source broke');
  Buffer[Offset] := Ord(FText[FPos]);
  Result := 1;
end;

function TOneWay.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := 0;
end;

function TOneWay.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('a one-way stream cannot seek');
end;

begin
  var Lines := TStringList.Create;
  var Source := TOneWay.Create('x'#$EF#$BB#$BF#$C3#$A9#13#10'last');
  var B: TBytes;
  SetLength(B, 1);
  Source.ReadBuffer(B, 1);
  Lines.LoadFromStream(Source);
  WriteLn(Lines.Count, ' ', Lines[0], ' ', Lines[1]);

  try
    Lines.LoadFromStream(TOneWay.Create('ab'#10'c!d'));
  except
    on E: EReadError do
      WriteLn(E.Message, ': ', Lines.Count, ' ', Lines[0], ' ', Lines[1]);
  end;

  Lines.LoadFromStream(TOneWay.Create(#$FF#$FE#$42#$30));
  WriteLn(Lines.Count, ' ', Lines[0]);
  Lines.LoadFromStream(TOneWay.Create(''));
  WriteLn(Lines.Count);

  var M := TMemoryStream.Create;
  var Z := TZCompressionStream.Create(M, TZCompressionLevel.zcDefault, 15);
  Z.WriteText('one'#10'two');
  Z.Close;
  M.Position := 0;
  Lines.LoadFromStream(TZDecompressionStream.Create(M), TEncoding.UTF8);
  WriteLn(Lines.Count, ' ', Lines[0], ' ', Lines[1]);
  Lines.Free;
end.
