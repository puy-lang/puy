/// Old comments.
unit Old;

interface

uses
  System.SysUtils;

type
  MarkAttribute = class(TCustomAttribute);

  /// A `box` of TArray\<T>, see `TOld`.
  /// Its \* and \_ are text.
  ///
  /// A second paragraph.
  ///
  /// One.
  ///
  /// Two:
  ///
  /// - a;
  /// - b: the
  ///   other.
  ///
  /// # Parameters
  /// - `T`: The type.
  ///
  /// # See Also
  /// - `System.SysUtils.EConvertError`
  TOld<T> = class
    /// The value, “é”.
    Value: T;
	/// Text first, with `X` and `code`.
	///
	/// # Parameters
	/// - `X`
	procedure Put(X: T);
  end;

/// Halves a number.
///
/// # Parameters
/// - `N`: An even number.
///
///   ```pascal ignore
///   if Odd(N) then
///     Exit;
///   ```
///
/// # Returns
/// The half.
///
/// # Raises
/// - `EArgumentException`: `N` is odd.
///
/// # Examples
/// ```pascal ignore
/// Half(4);
/// ```
function Half(N: Integer): Integer;

/// Above the attribute.
[Mark]
/// Below it, `X`.
procedure Split(X: Integer);

/// <param name="X">The text below would go under this.</param>
[Mark]
/// Below it.
procedure Joined(X: Integer);

/// <summary>Not closed: left to the reader.
/// <param name="X">The number.</param>
procedure Broken(X: Integer);

implementation

/// <summary>Not a documentation comment.</summary>
function Half(N: Integer): Integer;
begin
  Result := N div 2;
end;

procedure TOld<T>.Put(X: T);
begin
  Value := X;
end;

procedure Split(X: Integer);
begin
end;

procedure Joined(X: Integer);
begin
end;

procedure Broken(X: Integer);
begin
end;

end.
