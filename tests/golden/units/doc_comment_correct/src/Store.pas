/// A store. `<summary>` is not a tag in code, nor is a `TList<T>`, a < b, or <value>.
///
/// <details>
/// <summary>More</summary>
///
/// Text.
/// </details>
///
/// ```xml
/// <summary>Text</summary>
/// ```
unit Store;

interface

uses
  System.SysUtils;

type
  EReadingAlias = EArgumentException;

  /// Has a comment on the full declaration too.
  TBox<T> = class;

  /// A box.
  ///
  /// # Parameters
  /// - `T`: what it holds.
  TBox<T> = class
  public type
    EFull = class(Exception);
  public
    /// Maps the value.
    ///
    /// # Parameters
    /// - `U`: the type of the result.
    /// - `value`: in other cases.
    /// - no name: not checked.
    function Map<U>(Value: T): U;
  end;

  TOuter = class
  public type
    EInner = class(EReadingAlias);
  end;

  /// Called for each box.
  ///
  /// # Parameters
  /// - `Index`: the place.
  TVisit = procedure(Index: Integer);

  /// An event.
  ///
  /// # Parameters
  /// - `Index`: that of the type.
  TAlias = TVisit;

var
  /// An event.
  ///
  /// # Parameters
  /// - `Index`: that of the type.
  OnVisit: TVisit;

/// Loads.
///
/// # Parameters
/// - `&Type`: a name that is a reserved word.
///
/// # Raises
/// - `EReading`: from the unit it uses in `implementation`.
/// - `Reading.EReading`: with the unit.
/// - `EInner`: a class in a type.
/// - `TOuter.EInner`: the same.
/// - `TBox<T>.EFull`: in a generic type.
/// - `` Store.TBox<Integer>.EFull ``: the same, in a longer code span.
/// - `&EReading`: with the mark of an identifier.
/// - `EHidden`: a class of `implementation`.
/// - `EReadingAlias`: an alias.
/// - `EAccessViolation`: built in.
/// - `System.SysUtils.EConvertError`: with the unit.
/// - `EListError`: from the unit that `Reading` uses.
procedure Load(const &Type: string);

implementation

uses
  Reading;

type
  EHidden = class(Exception);

function TBox<T>.Map<U>(Value: T): U;
begin
  Result := Default(U);
end;

procedure Load(const &Type: string);
begin
  if &Type = '' then
    raise EHidden.Create('empty');
  Read(&Type);
end;

end.
