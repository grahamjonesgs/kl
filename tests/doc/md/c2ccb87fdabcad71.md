Combining.

Can't be `dyn`: it has the constant `N`, which a trait object can't provide (it has no receiver to find the type by).