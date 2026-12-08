program RecordManagedFieldsCopy;

// Records with managed fields copied into array elements and instance fields, returned from
// functions and lent from an instance to a `var` parameter: each copy counts the strings, arrays
// and reference counted instances of its fields and lets go of the ones it replaces, records
// freed and made again keep their own values, touching a lent field of an instance through
// another path is an `EAliasError`, and freeing the instance during the call raises
// `EAccessViolation` with every value let go of (no leak).

uses
  System.SysUtils;

type
  TTag = class(TRefObject)
    Name: string;
    constructor Create(const AName: string);
    destructor Destroy; override;
  end;

  TItem = record
    Name: string;
    Tags: TArray<Integer>;
    Tag: TTag;
    N: Integer;
  end;

  TBox = class
    R: TItem;
    S: string;
    N: Integer;
  end;

var
  G: TBox;

constructor TTag.Create(const AName: string);
begin
  Name := AName;
end;

destructor TTag.Destroy;
begin
  WriteLn('destroy ', Name);
  inherited;
end;

function Make(const S: string; N: Integer): TItem;
begin
  Result := Default(TItem);
  Result.Name := S + IntToStr(N);
  SetLength(Result.Tags, N);
  Result.N := N;
end;

procedure Rename(var R: TItem; const S: string);
begin
  R.Name := R.Name + S;
  R.N := R.N + 1;
  try
    WriteLn('through G: ', G.R.Name);
  except
    on E: EAliasError do
      WriteLn('through G: ', E.Message);
  end;
  WriteLn('other field: ', G.N);
end;

procedure Grow(var S: string; var N: Integer);
begin
  S := S + '!';
  N := N + 1;
end;

procedure FreeDuring(var R: TItem);
begin
  R.Name := 'gone';
  R.Tag := TTag.Create('freed with the box');
  G.Free;
end;

procedure Run;
var
  L: array of TItem;
  A: TItem;
  B: TBox;
  I: Integer;
begin
  SetLength(L, 3);
  for I := 0 to 5 do
    L[I mod 3] := Make('item', I);
  for I := 0 to 2 do
    WriteLn(L[I].Name, ' ', Length(L[I].Tags), ' ', L[I].N);

  A := L[1];
  A.Tag := TTag.Create('first');
  L[0] := A;
  A.Tag := TTag.Create('second');
  WriteLn('copies: ', L[0].Tag.Name, ' ', A.Tag.Name);
  L[0] := A;
  WriteLn('replaced: ', L[0].Tag.Name);

  B := TBox.Create;
  G := B;
  B.N := 7;
  B.R := L[0];
  L[0] := Default(TItem);
  A := Default(TItem);
  WriteLn('in the box: ', B.R.Name, ' ', B.R.Tag.Name, ' ', A.N);
  Rename(B.R, '+');
  WriteLn('renamed: ', B.R.Name, ' ', B.R.N);
  B.S := 'box';
  Grow(B.S, B.N);
  WriteLn('grown: ', B.S, ' ', B.N);
  B.R := Make('again', 2);
  WriteLn('again: ', B.R.Name, ' ', Length(B.R.Tags));

  try
    FreeDuring(B.R);
  except
    on E: EAccessViolation do
      WriteLn('freed: ', E.ClassName);
  end;
end;

begin
  Run;
  WriteLn('done');
end.
