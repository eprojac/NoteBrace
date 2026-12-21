// Adds up what is in the basket and says what it costs, with the discount of the day already taken off at the end.
function total(basket, discount) {
	let sum = 0;
	for (const item of basket) {
		if (item.price > 0) {
			sum += item.price * item.count;
		}
	}
	return sum - discount(sum);
}
