/// Shapes.
///
/// # Raises
/// - `ENoShape`: never.
unit Shapes;

interface

uses
  Drawing;

type
  /// Lost: only the forward declaration has it.
  TNode = class;

  /// Kept for the reader of the source.
  TLeaf = class;

  TNode = class
    Leaf: TLeaf;
    /// Finds a node.
    ///
    /// # Parameters
    /// - `Name`: the name.
    /// - `Index`: the place of the node.
    ///
    /// # Raises
    /// - `TLeaf`: a class, but not an exception.
    /// - `Shapes.EMissing`: the same with the unit.
    function Find(const AName: string; Index: Integer): TNode;
    /// The node at a place.
    ///
    /// # Parameters
    /// - `Position`: the place.
    property Items[Index: Integer]: string read GetItem;
  private
    function GetItem(Index: Integer): string;
  end;

  /// A leaf.
  TLeaf = class
  end;

  /// A pair.
  ///
  /// # Parameters
  /// - `U`: not a type parameter.
  TPair<K, V> = record
    Key: K;
    Value: V;
  end;

  /// Called for each shape.
  ///
  /// # Parameters
  /// - `Shape`: the shape.
  TVisit = reference to procedure(AShape: TNode);

/// The area.
///
/// # Parameters
/// - `W`: the width.
///   `Height` is a word of the text here.
/// - `Height`: the height.
///
/// ```pascal
/// //# var X := 1;
/// Area(1, 2);
/// ```
///
/// # Raises
/// - `EOverflow`: too large.
/// - `TInstant`: a type of `System` that the unit uses.
/// - `EPen`: only in the `implementation` of `Drawing`.
function Area(W, H: Integer): Integer;

/// Takes nothing.
///
/// # Parameters
/// - `X`: there is none.
procedure Clear;

{$WARN unknown-doc-parameter OFF}
/// Not reported.
///
/// # Parameters
/// - `X`: there is none.
procedure Quiet;

implementation

var
  Start: TInstant;

function TNode.Find(const AName: string; Index: Integer): TNode;
begin
  Result := nil;
end;

function TNode.GetItem(Index: Integer): string;
begin
  Result := '';
end;

function Area(W, H: Integer): Integer;
begin
  Result := W * H;
  if Start = Default(TInstant) then
    Result := 0;
end;

procedure Clear;
begin
end;

procedure Quiet;
begin
end;

end.
