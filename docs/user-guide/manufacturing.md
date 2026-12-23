# Manufacturing

**Who:** production planners; storekeepers for components.

> Manufacturing is a **foundation slice**: bills of materials and production orders. No routings, work centres, labour or overhead
> costing, or work in progress. Components are issued at average cost.

## Bills of materials

**Manufacturing > Bills of materials > New BOM version**: choose the finished product, then **Add component** with quantity per unit and
an optional scrap percentage. Saving again adds a new version; production orders use the highest version unless told otherwise.

## Production orders

1. **Manufacturing > Production orders > New production order**: product, quantity, component warehouse and due date.
2. **Release**: reserves the components.
3. **Complete**: enter the quantity produced and where to **Receive at**. Components are taken out (backflush) and the product is
   received. **Reverse** undoes a completion; **Cancel order** stops an order.

## Component shortages

**Manufacturing > Component shortages** lists components of draft, released and in-progress orders that free stock does not cover
(free stock is on hand minus other reservations). The Production orders page also has a **Shortages** button.

## Common mistakes

- **Completing with missing components.** Check shortages and receive or transfer first.
- **Editing a completed order.** Reverse the completion instead.
- **Expecting a cost report.** Completion posts stock values at average cost; there is no order costing.
