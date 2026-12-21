export interface Item{name:string;price:number;count:number}
export class Basket{private items:Item[]=[];add(name:string,price:number,count=1){const found=this.items.find(i=>i.name===name);if(found){found.count+=count}else{this.items.push({name,price,count})}}
total():number{return this.items.reduce((sum,i)=>sum+i.price*i.count,0)}
describe():string{return this.items.map(i=>`${i.count} × ${i.name}`).join(", ")}}
