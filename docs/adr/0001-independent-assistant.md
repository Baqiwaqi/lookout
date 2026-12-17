# Keep the assistant independent of its hosts

The CLI and a future desktop host need identical rules for consent, turn limits and history. The assistant owns the `Model` and `Capture` interfaces, both adapters implement them, and each host supplies the implementations. Separate Cargo packages let us test those rules with fixtures even if we remove the entire desktop directory.
