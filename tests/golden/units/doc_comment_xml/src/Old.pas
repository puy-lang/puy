/// <summary>Old comments.</summary>
unit Old;

interface

uses
  System.SysUtils;

type
  MarkAttribute = class(TCustomAttribute);

  /// <summary>
  ///   A <c>box</c> of TArray&lt;T&gt;, see <see cref="T:TOld"/>.
  ///   Its * and _ are text.
  ///
  ///   A second paragraph.
  /// </summary>
  /// <typeparam name="T">The type.</typeparam>
  /// <remarks>
  ///   <para>One.</para>
  ///   <para>Two:</para>
  ///   <list type="bullet">
  ///     <item><description>a;</description></item>
  ///     <item><term>b</term><description>the
  ///     other.</description></item>
  ///   </list>
  /// </remarks>
  /// <seealso cref="System.SysUtils|EConvertError"/>
  TOld<T> = class
    /// <summary>The value, “é”.</summary>
    Value: T;
	/// Text first, with <paramref name="X"/> and `code`.
	/// <param name="X"></param>
	procedure Put(X: T);
  end;

/// <summary>Halves a number.</summary>
/// <param name="N">
///   An even number.
///   <code>
///     if Odd(N) then
///       Exit;
///   </code>
/// </param>
/// <returns>The half.</returns>
/// <exception cref="EArgumentException"><paramref name="N"/> is odd.</exception>
/// <example>
///   <code>
///   Half(4);
///   </code>
/// </example>
function Half(N: Integer): Integer;

/// <summary>Above the attribute.</summary>
[Mark]
/// Below it, <paramref name="X"/>.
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
