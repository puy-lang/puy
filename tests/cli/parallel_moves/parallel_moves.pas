program ParallelMoves;

// The contents of what TParallel.Map returns, and of the array of the items handed to an isolate
// of the pool, move without being copied where nothing else refers to them (docs/spec/isolates.md
// 3.2, 17.2): the peak of the process grows by one block less than a copy needs. Contents
// something else refers to are copied: the global array the function returns again keeps its
// elements. Through the puy command, whose host measures the memory of the process.

uses
  Puy.Isolates,
  Puy.Runtime,
  System.SysUtils;

const
  Size = 16000000;

type
  TPart = record
    Data: TBytes;
    Tag: Integer;
  end;

  TBlock = record
    Data: array[0..9999] of Int64;
  end;

var
  Kept: TBytes;

function OneIsolate: TParallelOptions;
begin
  Result := Default(TParallelOptions);
  Result.MaxIsolates := 1;
end;

function Make(const Tag: Integer): TPart;
begin
  Result := Default(TPart);
  SetLength(Result.Data, Size);
  Result.Data[Size - 1] := Tag;
  Result.Tag := Tag;
end;

function Keep(const Tag: Integer): TBytes;
begin
  if Length(Kept) = 0 then
    Kept := [1, 2, 3];
  Kept[0] := Kept[0] + Tag;
  Result := Kept;
end;

function LastOf(const Block: TBlock): Integer;
begin
  Result := Integer(Block.Data[High(Block.Data)]);
end;

// How many times Size the peak has grown since the use of memory was Before
function Blocks(Before: Int64): string;
begin
  Result := Format('%.1f', [(TMemory.Peak - Before) / Size]);
end;

procedure Results;
begin
  var Before := TMemory.Used;
  var Parts := TParallel.Map<Integer, TPart>([7], Make, OneIsolate);
  WriteLn('results: ', Blocks(Before), ', ', Parts[0].Data[Size - 1], ' ', Parts[0].Tag);
end;

procedure Shared;
begin
  for var I := 1 to 2 do
  begin
    var Got := TParallel.Map<Integer, TBytes>([10, 20], Keep, OneIsolate);
    WriteLn('shared: ', Length(Got[0]), ' ', Got[0][0], ' ', Length(Got[1]), ' ', Got[1][0]);
  end;
end;

procedure Items;
begin
  var List: TArray<TBlock>;
  SetLength(List, 200);
  List[199].Data[9999] := 9;
  var Options := OneIsolate;
  Options.ChunkSize := 200;
  var Before := TMemory.Used;
  var Got := TParallel.Map<TBlock, Integer>(List, LastOf, Options);
  WriteLn('items: ', Blocks(Before), ', ', Got[199]);
end;

begin
  Results;
  Shared;
  Items;
end.
