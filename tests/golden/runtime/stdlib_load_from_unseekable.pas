program StdlibLoadFromUnseekable;

// TMemoryStream.LoadFromStream takes what is left of a stream that cannot seek in place of its
// contents; when reading fails, what was read before stays
// (docs/spec/stdlib/System.Classes/TStream.md 4).

uses
  System.SysUtils, System.Classes;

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
  var M := TStringStream.Create('longer than what is loaded');
  M.Position := 5;
  var Source := TOneWay.Create('0123456789');
  var B: TBytes;
  SetLength(B, 4);
  Source.ReadBuffer(B, 4);
  M.LoadFromStream(Source);
  WriteLn(M.Size, ' ', M.Position, ' ', M.DataString);

  try
    M.LoadFromStream(TOneWay.Create('ab!cd'));
  except
    on E: EReadError do
      WriteLn(E.ClassName, ': ', E.Message, ', left: ', M.DataString);
  end;
end.
