program ArrayEditCounts;

{$WARN unused-value OFF}

uses System.SysUtils;

// `Copy`, `+`, `Insert`, `Delete`, `SetLength` and the copy of a written value open array
// parameter count the references the elements hold (lifetime.md 3.1): the elements outlive the
// array they came from, and each token is freed once, when nothing holds it any more (a
// temporary may hold it until the routine ends; lifetime.md 3.4). The references of `TItem` are
// not its first field, so a look at the first slot of an element alone would miss them.

type
  IToken = interface
    function Name: string;
  end;

  TToken = class(TInterfacedObject, IToken)
  private
    FName: string;
  public
    constructor Create(const AName: string);
    destructor Destroy; override;
    function Name: string;
  end;

  TItem = record
    Id: Integer;
    Text: string;
    Token: IToken;
  end;

constructor TToken.Create(const AName: string);
begin
  inherited Create;
  FName := AName;
end;

destructor TToken.Destroy;
begin
  WriteLn('  free ', FName);
  inherited Destroy;
end;

function TToken.Name: string;
begin
  Result := FName;
end;

function Item(Id: Integer; const Name: string): TItem;
begin
  Result := Default(TItem);
  Result.Id := Id;
  Result.Text := Name + IntToStr(Id);
  Result.Token := TToken.Create(Result.Text);
end;

function Make(const Name: string; Count: Integer): TArray<TItem>;
var
  I: Integer;
begin
  SetLength(Result, Count);
  for I := 0 to Count - 1 do
    Result[I] := Item(I, Name);
end;

procedure Show(const Title: string; const A: array of TItem);
var
  I: Integer;
begin
  Write(Title, ':');
  for I := 0 to High(A) do
    if A[I].Token = nil then
      Write(' ', A[I].Id, '=nil')
    else
      Write(' ', A[I].Id, '=', A[I].Text, '/', A[I].Token.Name);
  WriteLn;
end;

procedure CopyAndConcat;
var
  A, B, C: TArray<TItem>;
begin
  A := Make('a', 3);
  B := Copy(A, 1, 2);
  A := nil;
  Show('copy', B);
  A := Make('b', 1);
  C := B + A;
  A := nil;
  B := nil;
  Show('concat', C);
end;

procedure InsertAndDelete;
var
  A, B: TArray<TItem>;
begin
  A := Make('c', 2);
  B := Make('d', 2);
  Insert(B, A, 1);
  Insert(B, A, Length(A));
  B := nil;
  Insert(Item(9, 'e'), A, Length(A));
  Show('insert', A);
  Delete(A, 1, 2);
  Show('delete', A);
  Delete(A, 1, 3);
  Show('delete', A);
end;

procedure Lengths;
var
  A, B: TArray<TItem>;
begin
  A := Make('f', 3);
  B := A;
  SetLength(B, 2);
  A := nil;
  Show('shared, shorter', B);
  A := B;
  SetLength(B, 3);
  A := nil;
  Show('shared, longer', B);
  SetLength(B, 1);
  Show('own, shorter', B);
end;

procedure ByValue(A: array of TItem);
begin
  A[0].Token := nil;
  A[0].Text := 'changed';
  Show('inside', A);
end;

procedure Values;
var
  A: TArray<TItem>;
  R, S: TItem;
begin
  A := Make('g', 2);
  ByValue(A);
  Show('outside', A);
  R := A[1];
  S := R;
  S.Id := 7;
  A := nil;
  R := Default(TItem);
  Show('record', [S]);
end;

procedure OneSlot;
var
  Names, Kept: TArray<string>;
  Tokens, Some: TArray<IToken>;
begin
  Names := ['x' + IntToStr(1), 'x' + IntToStr(2)];
  Kept := Copy(Names, 1, 1) + Names;
  Insert('x' + IntToStr(3), Kept, 1);
  Names := nil;
  WriteLn('strings: ', string.Join(' ', Kept));
  Tokens := [TToken.Create('t1'), TToken.Create('t2')];
  Some := Copy(Tokens, 1, 1);
  Tokens := nil;
  WriteLn('interface: ', Some[0].Name);
end;

begin
  CopyAndConcat;
  InsertAndDelete;
  Lengths;
  Values;
  OneSlot;
end.
