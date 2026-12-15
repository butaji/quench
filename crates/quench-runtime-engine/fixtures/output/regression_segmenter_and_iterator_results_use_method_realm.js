
            var foreign=$262.createRealm().global;
            var segmenter=new Intl.Segmenter('en');
            var local=segmenter.segment('AB');
            print(Object.getPrototypeOf(foreign.Intl.Segmenter.prototype.resolvedOptions.call(segmenter))===foreign.Object.prototype);
            var source=foreign.Intl.Segmenter.prototype.segment.call(segmenter,'AB');
            var foreignSegments=new foreign.Intl.Segmenter('en').segment('AB');
            print(Object.getPrototypeOf(source)===Object.getPrototypeOf(foreignSegments));
            print(Object.getPrototypeOf(foreignSegments.containing.call(local,0))===foreign.Object.prototype);
            var foreignIterator=foreignSegments[Symbol.iterator].call(local);
            var iterator=local[Symbol.iterator]();
            print(Object.getPrototypeOf(foreignIterator)===Object.getPrototypeOf(foreignSegments[Symbol.iterator]()));
            print(Object.getPrototypeOf(Object.getPrototypeOf(foreignIterator))===foreign.Iterator.prototype);
            var next=Object.getPrototypeOf(foreignIterator).next;
            var result=next.call(iterator);
            print(Object.getPrototypeOf(result)===foreign.Object.prototype && Object.getPrototypeOf(result.value)===foreign.Object.prototype);
            var result=Object.getPrototypeOf(iterator).next.call(foreignIterator);
            print(Object.getPrototypeOf(result)===Object.prototype && Object.getPrototypeOf(result.value)===Object.prototype);
            print(Object.getPrototypeOf(foreign.Iterator.from([1]).map(value=>value).next())===foreign.Object.prototype);
            var prototype=foreign.Iterator.prototype;var object=foreign.Object.prototype;
            foreign.Iterator={};foreign.Object={};$262.gc();
            var iterator=foreignSegments[Symbol.iterator]();
            print(Object.getPrototypeOf(Object.getPrototypeOf(iterator))===prototype && Object.getPrototypeOf(iterator.next())===object);
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
