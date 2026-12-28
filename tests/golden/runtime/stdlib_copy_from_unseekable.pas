program StdlibCopyFromUnseekable;

// A source that cannot seek has no start to go back to and no size: CopyFrom without a count
// reads from its position to its end, over the pieces it gives, and never seeks
// (docs/spec/stdlib/System.Classes/TStream.md 2). A count works as for any source.

uses
  System.SysUtils, System.Classes;

type
  // The bytes 0, 1, 2, … (mod 251), Len of them, given at most Piece at a time; a FailAt of 0 or
  // more fails there
  TOneWay = class(TStream)
  private
    FLen: Integer;
    FPiece: Integer;
    FFailAt: Integer;
    FPos: Integer;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(Len, Piece: Integer; FailAt: Integer = -1);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

  // In memory, but it says that it cannot seek
  TOneWayMemory = class(TMemoryStream)
  protected
    function GetCanSeek: Boolean; override;
  end;

constructor TOneWay.Create(Len, Piece, FailAt: Integer);
begin
  inherited Create;
  FLen := Len;
  FPiece := Piece;
  FFailAt := FailAt;
end;

function TOneWay.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TOneWay.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if (FFailAt >= 0) and (FPos >= FFailAt) then
    raise EReadError.Create('the source broke');
  Result := 0;
  while (Result < Count) and (Result < FPiece) and (FPos < FLen) do
  begin
    Buffer[Offset + Result] := FPos mod 251;
    Inc(Result);
    Inc(FPos);
  end;
end;

function TOneWay.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := 0;
end;

function TOneWay.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('a one-way stream cannot seek');
end;

function TOneWayMemory.GetCanSeek: Boolean;
begin
  Result := False;
end;

// Whether M holds the bytes of a TOneWay from Start on
function Follows(M: TMemoryStream; Start: Integer): Boolean;
begin
  var B := M.ToBytes;
  for var I := 0 to High(B) do
    if B[I] <> (Start + I) mod 251 then
      Exit(False);
  Result := True;
end;

begin
  // Longer than the 64 KB moved at a time, in pieces that do not divide it
  var M := TMemoryStream.Create;
  WriteLn('all: ', M.CopyFrom(TOneWay.Create(150000, 1000)), ' ', M.Size, ' ', Follows(M, 0));

  // Read in part before: from there, after what the destination has
  var Source := TOneWay.Create(100, 7);
  var B: TBytes;
  SetLength(B, 10);
  Source.ReadBuffer(B, 10);
  M := TMemoryStream.Create;
  WriteLn('count: ', M.CopyFrom(Source, 20), ' ', M.Size);
  WriteLn('the rest: ', M.CopyFrom(Source), ' ', M.Size, ' ', Follows(M, 10));
  WriteLn('at the end: ', M.CopyFrom(Source), ' ', M.Size);
  WriteLn('empty: ', M.CopyFrom(TOneWay.Create(0, 7)), ' ', M.Size);
  try
    M.CopyFrom(TOneWay.Create(5, 7), 6);
  except
    on E: EReadError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;

  // CanSeek decides, not the class
  var Memory := TOneWayMemory.Create;
  Memory.WriteText('abcdef');
  Memory.Position := 2;
  var Text := TStringStream.Create;
  WriteLn('memory: ', Text.CopyFrom(Memory), ' ', Text.DataString);

  // The failures of both sides go to the caller
  M := TMemoryStream.Create;
  try
    M.CopyFrom(TOneWay.Create(100, 7, 14));
  except
    on E: EReadError do
      WriteLn(E.ClassName, ': ', E.Message, ', ', M.Size, ' copied');
  end;
  try
    Source.CopyFrom(TOneWay.Create(3, 7));
  except
    on E: EWriteError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
